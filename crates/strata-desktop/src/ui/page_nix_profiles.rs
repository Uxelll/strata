//! Workspace 5: Official `nix profile` Management (`nix_profiles`).
//!
//! Graphical workbench directly powered by the 8 official `nix profile` commands:
//! `list`, `add`, `remove`, `upgrade`, `history`, `diff-closures`, `rollback`, and `wipe-history`.

use super::design_system::{
    badge, btn, btn_click, callout, code_pill, empty_state, eyebrow, inset_box, kv_row, list_row,
    loading_state, metric_tile, page_header, panel, panel_active, section_header, separator,
    split_two_col, BadgeTone, BtnVariant,
};
use super::state::{ConfirmAction, WorkerMsg};
use super::StrataApp;
use crate::lifecycle::diff_system_generations;
use crate::nix_profiles::{
    detect_profile_package_conflicts, inspect_store_dependencies, profile_add_packages,
    profile_diff_closures, profile_upgrade_packages, validate_custom_profile_path,
    HistoryChangeKind, ProfileFormat,
};
use crate::schema::is_valid_pkg_attr;
use crate::state::{add_packages, list_packages};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};
use std::path::PathBuf;

impl StrataApp {
    fn active_managed_profile(&self) -> Option<(String, PathBuf, ProfileFormat)> {
        let snap = self.nix_profiles.snapshot.as_ref()?;
        Some((
            snap.selected_name.clone(),
            snap.selected_path.clone(),
            snap.selected_format,
        ))
    }

    pub(super) fn action_open_custom_nix_profile(&mut self, cx: &mut Context<Self>) {
        let raw = self
            .nix_profiles
            .custom_path
            .read(cx)
            .text()
            .trim()
            .to_string();
        if raw.is_empty() {
            self.set_status(
                false,
                "Enter a profile name (e.g. dev) or absolute path.",
                cx,
            );
            return;
        }
        match validate_custom_profile_path(&raw) {
            Ok(path) => {
                self.nix_profiles.selected_profile_path = Some(path.clone());
                self.nix_profiles
                    .custom_path
                    .update(cx, |i, cx| i.clear(cx));
                self.nix_profiles.compare_from_gen = None;
                self.nix_profiles.compare_to_gen = None;
                self.trigger_async_nix_profiles(
                    Some(&format!(
                        "Switched view to Nix profile '{}'.",
                        path.display()
                    )),
                    cx,
                );
            }
            Err(e) => self.set_status(false, e, cx),
        }
    }

    pub(super) fn action_add_profile_package(&mut self, cx: &mut Context<Self>) {
        let Some((name, path, fmt)) = self.active_managed_profile() else {
            self.set_status(false, "Wait for profile discovery to finish first.", cx);
            return;
        };
        if !fmt.is_compatible_with_nix_profile() {
            self.set_status(
                false,
                format!(
                    "Profile '{}' ({}) cannot be modified with `nix profile add`. Switch to a compatible profile first.",
                    name,
                    fmt.label()
                ),
                cx,
            );
            return;
        }
        let raw = self.nix_profiles.pkg_add.read(cx).text().trim().to_string();
        if raw.is_empty() {
            self.set_status(
                false,
                "Enter a package name (e.g. ripgrep) or flake installable (e.g. nixpkgs#jq).",
                cx,
            );
            return;
        }
        self.nix_profiles.pkg_add.update(cx, |i, cx| i.clear(cx));
        let cfg = self.cfg.clone();
        self.spawn_worker(
            &format!("Running `nix profile add` on '{}'...", name),
            move |tx| {
                let res = profile_add_packages(&cfg, &path, &raw, None, &mut |ev| {
                    let _ = tx.send(WorkerMsg::Progress(ev));
                });
                let _ = tx.send(match res {
                    Ok(m) => WorkerMsg::Finished {
                        ok: true,
                        summary: m,
                    },
                    Err(e) => WorkerMsg::Finished {
                        ok: false,
                        summary: e,
                    },
                });
            },
            cx,
        );
    }

    pub(super) fn render_page_nix_profiles(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;

        let selected_opt = self.active_managed_profile();
        let can_mutate = selected_opt
            .as_ref()
            .is_some_and(|(_, _, f)| f.is_compatible_with_nix_profile());
        let has_existing_pkgs = self
            .nix_profiles
            .snapshot
            .as_ref()
            .is_some_and(|s| !s.packages.is_empty());
        let has_multiple_gens = self
            .nix_profiles
            .snapshot
            .as_ref()
            .is_some_and(|s| s.generations.len() > 1);

        let hdr_actions = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .child(btn_click(
                "np-refresh",
                "Refresh",
                BtnVariant::Tonal,
                self.nix_profiles.loading,
                &t,
                cx.listener(|this, _, _, cx| {
                    this.trigger_async_nix_profiles(
                        Some("Refreshed Nix profile packages, history, and closure diffs."),
                        cx,
                    );
                }),
            ))
            .child(btn_click(
                "np-rb-hdr",
                "Rollback Previous",
                BtnVariant::Secondary,
                !has_multiple_gens,
                &t,
                cx.listener(|this, _, _, cx| {
                    let Some((name, path, _)) = this.active_managed_profile() else {
                        return;
                    };
                    this.open_confirm(
                        "Roll Back Nix Profile",
                        format!("Run `nix profile rollback` on '{}' to restore the previous generation?", name),
                        Some(format!("Command: nix profile rollback --profile {}", path.display())),
                        "Rollback Profile",
                        true,
                        ConfirmAction::RollbackNixProfile {
                            name,
                            path,
                            generation: None,
                        },
                        cx,
                    );
                }),
            ))
            .child(btn_click(
                "np-upg-all",
                "Upgrade All",
                BtnVariant::Primary,
                !can_mutate || !has_existing_pkgs,
                &t,
                cx.listener(|this, _, _, cx| {
                    let Some((name, path, _)) = this.active_managed_profile() else {
                        return;
                    };
                    this.open_confirm(
                        "Upgrade Profile Packages",
                        format!(
                            "Run `nix profile upgrade --all` on '{}' to update all unlocked flake packages?",
                            name
                        ),
                        Some(format!(
                            "Command: nix profile upgrade --all --profile {}\n\nNote: Packages installed from pinned/locked flake URLs stay at their pinned revision.",
                            path.display()
                        )),
                        "Upgrade All",
                        false,
                        ConfirmAction::UpgradeAllProfilePackages { name, path },
                        cx,
                    );
                }),
            ))
            .into_any_element();

        let Some(snap) = self.nix_profiles.snapshot.clone() else {
            return div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(page_header(
                    "Nix Profiles",
                    "Manage real Nix profiles directly with `nix profile` — inspect installed packages, view generation history, compare closures, upgrade, roll back, and clean up old generations.",
                    Some(hdr_actions),
                    &t,
                ))
                .child(loading_state(
                    "Running `nix profile list`, `history`, and `diff-closures`...",
                    &t,
                ))
                .into_any_element();
        };

        let sel_summary = snap.profiles.iter().find(|p| p.path == snap.selected_path);
        let cur_gen_str = sel_summary
            .and_then(|p| p.current_generation)
            .map(|g| format!("Generation {}", g))
            .unwrap_or_else(|| match snap.selected_format {
                ProfileFormat::Uninitialized => "Not created yet".into(),
                _ => "—".into(),
            });
        let upgradable_n = snap.packages.iter().filter(|p| p.upgradable).count();

        // 1. Managed Profile Selector & Identity Banner
        let mut profile_banner = panel(&t)
            .child(section_header(
                format!("Managed Profile: {}", snap.selected_name),
                Some("Select which Nix profile `--profile <path>` commands operate on, or open any custom profile path"),
                Some(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .when(sel_summary.is_some_and(|p| p.is_active), |d| {
                            d.child(badge("DEFAULT (~/.nix-profile)", BadgeTone::Ok, &t))
                        })
                        .child(badge(
                            snap.selected_format.label(),
                            match snap.selected_format {
                                ProfileFormat::NixProfileV3 | ProfileFormat::NixProfileV2 => BadgeTone::Ok,
                                ProfileFormat::Empty | ProfileFormat::Uninitialized => BadgeTone::Info,
                                ProfileFormat::LegacyNixEnv => BadgeTone::Warn,
                                ProfileFormat::Broken => BadgeTone::Err,
                            },
                            &t,
                        ))
                        .into_any_element(),
                ),
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.0))
                    .children(snap.profiles.iter().enumerate().map(|(ix, prof)| {
                        let is_sel = prof.path == snap.selected_path;
                        let target_path = prof.path.clone();
                        let label = if prof.is_active {
                            format!("{} (default · {} pkg)", prof.name, prof.package_count)
                        } else {
                            format!("{} ({} pkg)", prof.name, prof.package_count)
                        };
                        btn(
                            format!("np-sel-{}", ix),
                            label,
                            if is_sel { BtnVariant::ChipActive } else { BtnVariant::ChipIdle },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.nix_profiles.selected_profile_path = Some(target_path.clone());
                            this.nix_profiles.compare_from_gen = None;
                            this.nix_profiles.compare_to_gen = None;
                            this.trigger_async_nix_profiles(None, cx);
                        }))
                    })),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w(px(220.0)).child(self.nix_profiles.custom_path.clone()))
                    .child(
                        btn("np-open-custom", "Open / New Profile Path", BtnVariant::Secondary, false, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.action_open_custom_nix_profile(cx);
                            })),
                    ),
            )
            .child(
                inset_box(&t).child(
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
                                .items_center()
                                .gap(px(8.0))
                                .child(eyebrow("PROFILE PATH", &t).w(px(95.0)).flex_shrink_0())
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(180.0))
                                        .font_family("JetBrains Mono")
                                        .text_size(px(11.5))
                                        .text_color(t.fg)
                                        .child(snap.selected_path.display().to_string()),
                                ),
                        )
                        .when_some(
                            sel_summary
                                .filter(|p| !p.target_store_path.is_empty())
                                .map(|p| p.target_store_path.clone()),
                            |d, sp| {
                                d.child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(eyebrow("STORE TARGET", &t).w(px(95.0)).flex_shrink_0())
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(180.0))
                                                .font_family("JetBrains Mono")
                                                .text_size(px(11.0))
                                                .text_color(t.fg_muted)
                                                .child(sp),
                                        ),
                                )
                            },
                        ),
                ),
            );

        // Compatibility / Error Callouts
        if !snap.env_info.nix_available {
            profile_banner = profile_banner.child(callout(
                BadgeTone::Err,
                "Nix CLI Not Found",
                "The `nix` command is not available in PATH. Verify your Nix installation before managing profiles.",
                None,
                &t,
            ));
        } else if snap.selected_format == ProfileFormat::LegacyNixEnv {
            profile_banner = profile_banner.child(callout(
                BadgeTone::Warn,
                "Incompatible Legacy `nix-env` Profile (manifest.nix)",
                "This profile was created by legacy `nix-env` and uses `manifest.nix`. The modern `nix profile` commands require a JSON manifest (`manifest.json`) and cannot modify legacy profiles directly.\n\nTo use `nix profile` safely, either open a separate profile path above, or back up your `nix-env -q` list and remove the legacy profile symlink before adding packages with `nix profile add`.",
                None,
                &t,
            ));
        } else if snap.selected_format == ProfileFormat::Broken {
            let rn = snap.selected_name.clone();
            let rp = snap.selected_path.clone();
            profile_banner = profile_banner.child(callout(
                BadgeTone::Err,
                "Broken Profile Symlink Detected",
                snap.selected_error.clone().unwrap_or_else(|| {
                    "This profile points to a missing or corrupt store path. Try rolling back to an earlier healthy generation.".into()
                }),
                Some(
                    btn("np-recover-broken", "Rollback Previous Generation", BtnVariant::Danger, false, &t)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_confirm(
                                "Recover Broken Profile",
                                format!("Run `nix profile rollback` on '{}' to restore a working generation?", rn),
                                None,
                                "Rollback Profile",
                                true,
                                ConfirmAction::RollbackNixProfile {
                                    name: rn.clone(),
                                    path: rp.clone(),
                                    generation: None,
                                },
                                cx,
                            );
                        }))
                        .into_any_element(),
                ),
                &t,
            ));
        } else if snap.selected_format == ProfileFormat::Uninitialized {
            profile_banner = profile_banner.child(callout(
                BadgeTone::Info,
                "Profile Not Initialized Yet",
                format!(
                    "'{}' does not exist on disk yet. Add your first package below and `nix profile add` will automatically create Generation 1.",
                    snap.selected_path.display()
                ),
                None,
                &t,
            ));
        } else if let Some(ref err) = snap.selected_error {
            profile_banner = profile_banner.child(callout(
                BadgeTone::Err,
                "Nix Profile Error",
                err.clone(),
                None,
                &t,
            ));
        }

        // 2. Summary Metric Tiles
        let summary_row = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(12.0))
            .child(metric_tile(
                "INSTALLED PACKAGES",
                snap.packages.len().to_string(),
                format!("{} upgradable via flake", upgradable_n),
                if snap.packages.is_empty() {
                    BadgeTone::Muted
                } else {
                    BadgeTone::Ok
                },
                &t,
            ))
            .child(metric_tile(
                "CURRENT GENERATION",
                cur_gen_str,
                format!("{} total generation(s) saved", snap.generations.len()),
                BadgeTone::Info,
                &t,
            ))
            .child(metric_tile(
                "HISTORY ENTRIES",
                snap.history.len().to_string(),
                "Tracked by `nix profile history`",
                BadgeTone::Muted,
                &t,
            ))
            .child(metric_tile(
                "NIX RUNTIME",
                if snap.env_info.daemon_socket_present {
                    "Daemon Online"
                } else {
                    "Local / Direct"
                },
                snap.env_info.nix_version.clone(),
                if snap.env_info.nix_available {
                    BadgeTone::Ok
                } else {
                    BadgeTone::Err
                },
                &t,
            ));

        // 3. Workspace Tabs
        let tab_bar = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .children(
                [
                    (0usize, format!("Packages ({})", snap.packages.len())),
                    (
                        1,
                        format!(
                            "History & Rollback ({})",
                            snap.history.len().max(snap.generations.len())
                        ),
                    ),
                    (
                        2,
                        format!("Closure Differences ({})", snap.closure_diffs.len()),
                    ),
                ]
                .into_iter()
                .map(|(ix, lbl)| {
                    let active = self.nix_profiles.active_tab == ix;
                    btn(
                        format!("np-tab-{}", ix),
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
                        this.nix_profiles.active_tab = ix;
                        cx.notify();
                    }))
                }),
            );

        // 4. Tab Content
        let tab_body: AnyElement = match self.nix_profiles.active_tab {
            1 => self.render_nix_profile_history_tab(&snap, can_mutate, cx),
            2 => self.render_nix_profile_diffs_tab(&snap, cx),
            _ => self.render_nix_profile_packages_tab(&snap, can_mutate, cx),
        };

        // 5. Environment Details & Recent Operations (compact collapsible footer)
        let active_link_str = snap
            .env_info
            .active_link_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "~/.nix-profile".into());
        let active_tgt_str = snap
            .env_info
            .active_link_target
            .clone()
            .unwrap_or_else(|| "(not linked yet)".into());

        let mut env_footer = panel(&t).child(section_header(
            "Nix Profile Environment & Audit Log",
            Some("Symlink layout, Nix daemon checks, and recent profile commands"),
            Some(
                btn(
                    "np-hist-tog",
                    if self.nix_profiles.show_history {
                        "Hide Details"
                    } else {
                        "Show Details"
                    },
                    BtnVariant::Secondary,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.nix_profiles.show_history = !this.nix_profiles.show_history;
                    cx.notify();
                }))
                .into_any_element(),
            ),
            &t,
        ));

        if self.nix_profiles.show_history {
            let env_left = inset_box(&t)
                .child(eyebrow("ENVIRONMENT", &t))
                .child(kv_row(
                    "Nix Version",
                    code_pill(snap.env_info.nix_version.clone(), &t).into_any_element(),
                    &t,
                ))
                .child(kv_row(
                    "Profiles Directory",
                    code_pill(snap.env_info.profiles_dir.display().to_string(), &t)
                        .into_any_element(),
                    &t,
                ))
                .child(kv_row(
                    "User Profile Link",
                    code_pill(active_link_str, &t).into_any_element(),
                    &t,
                ))
                .child(kv_row(
                    "Link Target",
                    code_pill(active_tgt_str, &t).into_any_element(),
                    &t,
                ));

            let diag_right = inset_box(&t)
                .child(eyebrow("CONSISTENCY CHECKS", &t))
                .children(snap.diagnostics.iter().map(|chk| {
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
                                chk.status.to_ascii_uppercase(),
                                BadgeTone::from_status(chk.status),
                                &t,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(160.0))
                                    .text_size(px(11.5))
                                    .text_color(t.fg_muted)
                                    .child(chk.detail.clone()),
                            ),
                    )
                }));

            env_footer = env_footer.child(split_two_col(
                env_left.into_any_element(),
                diag_right.into_any_element(),
            ));

            let recs = self.cached_history_for_categories(&["nix_profiles"], 8);
            if !recs.is_empty() {
                env_footer = env_footer
                    .child(separator(&t))
                    .child(eyebrow("RECENT OPERATIONS", &t))
                    .children(recs.into_iter().map(|r| {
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
                                    if r.ok { "OK" } else { "ERR" },
                                    if r.ok { BadgeTone::Ok } else { BadgeTone::Err },
                                    &t,
                                ))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(t.fg_muted)
                                        .child(r.timestamp_utc),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(180.0))
                                        .text_size(px(12.0))
                                        .text_color(t.fg)
                                        .child(r.summary),
                                ),
                        )
                    }));
            }
        }

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "Nix Profiles",
                "Manage real Nix profiles directly with `nix profile` — inspect installed packages, view generation history, compare closures, upgrade, roll back, and clean up old generations.",
                Some(hdr_actions),
                &t,
            ))
            .child(profile_banner)
            .child(summary_row)
            .child(tab_bar)
            .child(tab_body)
            .child(env_footer)
            .into_any_element()
    }

    fn render_nix_profile_packages_tab(
        &mut self,
        snap: &crate::nix_profiles::NixProfilesSnapshot,
        can_mutate: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let declared_pkgs = list_packages(&self.cached_doc());
        let conflicts = detect_profile_package_conflicts(&snap.packages, &declared_pkgs);
        let filter_q = self
            .nix_profiles
            .pkg_filter
            .read(cx)
            .text()
            .trim()
            .to_ascii_lowercase();
        let filtered_pkgs: Vec<_> = snap
            .packages
            .iter()
            .filter(|pkg| {
                filter_q.is_empty()
                    || pkg.element_name.to_ascii_lowercase().contains(&filter_q)
                    || pkg.attr_path.to_ascii_lowercase().contains(&filter_q)
                    || pkg.original_url.to_ascii_lowercase().contains(&filter_q)
                    || pkg.version.to_ascii_lowercase().contains(&filter_q)
            })
            .collect();

        let pending_add_preview = self.nix_profiles.pkg_add.read(cx).text().trim().to_string();
        let cmd_hint = if pending_add_preview.is_empty() {
            format!(
                "Runs: nix profile add --profile {} nixpkgs#<package>",
                snap.selected_path.display()
            )
        } else {
            format!(
                "Runs: nix profile add --profile {} {}",
                snap.selected_path.display(),
                pending_add_preview
            )
        };

        let mut pkgs_panel = panel(&t)
            .child(section_header(
                "Install Packages (`nix profile add`)",
                Some("Enter one or more nixpkgs names (e.g. ripgrep, jq) or full flake installables (e.g. github:owner/repo#pkg)"),
                Some(
                    btn("np-open-sys", "System Packages →", BtnVariant::Secondary, false, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.switch_to_page("packages", cx);
                        }))
                        .into_any_element(),
                ),
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w(px(240.0)).child(self.nix_profiles.pkg_add.clone()))
                    .child(btn_click(
                        "np-pkg-add",
                        "Add to Profile",
                        BtnVariant::Primary,
                        !can_mutate,
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.action_add_profile_package(cx);
                        }),
                    )),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .font_family("JetBrains Mono")
                    .text_size(px(11.0))
                    .text_color(t.fg_muted)
                    .child(cmd_hint),
            )
            .child(separator(&t))
            .child(section_header(
                format!("Installed Packages ({})", snap.packages.len()),
                Some("Output of `nix profile list --json` for the selected profile"),
                Some(
                    div()
                        .w(px(220.0))
                        .child(self.nix_profiles.pkg_filter.clone())
                        .into_any_element(),
                ),
                &t,
            ));

        if !conflicts.is_empty() {
            let body = conflicts
                .iter()
                .take(6)
                .map(|c| format!("• {}: {}", c.package, c.detail))
                .collect::<Vec<_>>()
                .join("\n");
            pkgs_panel = pkgs_panel.child(callout(
                BadgeTone::Warn,
                format!("Package Overlap Notice ({})", conflicts.len()),
                body,
                Some(
                    btn(
                        "np-rev-man",
                        "System Packages →",
                        BtnVariant::Tonal,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.switch_to_page("packages", cx);
                    }))
                    .into_any_element(),
                ),
                &t,
            ));
        }

        if snap.packages.is_empty() {
            pkgs_panel = pkgs_panel.child(empty_state(
                if snap.selected_format == ProfileFormat::Uninitialized {
                    "Profile Ready for First Package"
                } else {
                    "No Packages Installed in This Profile"
                },
                "Type a package name above (like `ripgrep`, `bat`, or `nixpkgs#jq`) and click Add to Profile.",
                &t,
            ));
        } else if filtered_pkgs.is_empty() {
            pkgs_panel = pkgs_panel.child(empty_state(
                "No Matching Packages",
                "Clear the filter box to see all installed packages in this profile.",
                &t,
            ));
        } else {
            let prof_path = snap.selected_path.clone();
            let sel_name = snap.selected_name.clone();
            pkgs_panel =
                pkgs_panel.children(filtered_pkgs.into_iter().enumerate().map(|(ix, pkg)| {
                    let first_sp = pkg.store_paths.first().cloned();
                    let el_deps = pkg.element_name.clone();
                    let promo_attr = crate::nix_profiles::promote_attr_from_profile_pkg(pkg);
                    let can_promo = is_valid_pkg_attr(&promo_attr);
                    let pp_upg = prof_path.clone();
                    let el_upg = pkg.element_name.clone();
                    let pp_rm = prof_path.clone();
                    let el_rm = pkg.element_name.clone();
                    let sn_rm = sel_name.clone();

                    let mut source_parts = Vec::new();
                    if !pkg.original_url.is_empty() {
                        source_parts.push(pkg.original_url.clone());
                    }
                    if !pkg.attr_path.is_empty() {
                        source_parts.push(pkg.attr_path.clone());
                    }
                    let src_line = if source_parts.is_empty() {
                        first_sp
                            .clone()
                            .unwrap_or_else(|| "(direct store path)".into())
                    } else {
                        source_parts.join(" · ")
                    };

                    list_row(&t)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(240.0))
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
                                        .child(code_pill(pkg.element_name.clone(), &t))
                                        .when(!pkg.version.is_empty(), |d| {
                                            d.child(badge(
                                                format!("v{}", pkg.version),
                                                BadgeTone::Info,
                                                &t,
                                            ))
                                        })
                                        .child(badge(
                                            if pkg.upgradable {
                                                "UPGRADABLE"
                                            } else {
                                                "PINNED"
                                            },
                                            if pkg.upgradable {
                                                BadgeTone::Ok
                                            } else {
                                                BadgeTone::Muted
                                            },
                                            &t,
                                        ))
                                        .when(pkg.priority != 5, |d| {
                                            d.child(code_pill(
                                                format!("priority {}", pkg.priority),
                                                &t,
                                            ))
                                        }),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .font_family("JetBrains Mono")
                                        .text_size(px(11.0))
                                        .text_color(t.fg_muted)
                                        .child(src_line),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(6.0))
                                .when_some(first_sp, |d, sp| {
                                    d.child(
                                        btn(
                                            format!("np-deps-{}", ix),
                                            "Deps",
                                            BtnVariant::Secondary,
                                            false,
                                            &t,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                let s2 = sp.clone();
                                                let s_sub = s2.clone();
                                                let e2 = el_deps.clone();
                                                this.trigger_async_info_modal(
                                                    &format!("Store Dependencies: {}", e2),
                                                    &s_sub,
                                                    move || {
                                                        let refs = inspect_store_dependencies(&s2)?;
                                                        Ok(if refs.is_empty() {
                                                            "(No direct Nix store references.)"
                                                                .into()
                                                        } else {
                                                            format!(
                                                        "{} direct /nix/store references:\n\n{}",
                                                        refs.len(),
                                                        refs.join("\n")
                                                    )
                                                        })
                                                    },
                                                    cx,
                                                );
                                            }),
                                        ),
                                    )
                                })
                                .when(can_promo, |d| {
                                    let pa = promo_attr.clone();
                                    d.child(
                                        btn(
                                            format!("np-prom-{}", ix),
                                            "Promote to System",
                                            BtnVariant::Secondary,
                                            false,
                                            &t,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                let cfg = this.cfg.clone();
                                                let a = pa.clone();
                                                this.run_save(
                                                    None,
                                                    move || add_packages(&cfg, &[a]),
                                                    cx,
                                                );
                                            }),
                                        ),
                                    )
                                })
                                .when(pkg.upgradable, |d| {
                                    d.child(btn_click(
                                        format!("np-upg-{}", ix),
                                        "Upgrade",
                                        BtnVariant::Tonal,
                                        !can_mutate,
                                        &t,
                                        cx.listener(move |this, _, _, cx| {
                                            let cfg = this.cfg.clone();
                                            let pp = pp_upg.clone();
                                            let el = el_upg.clone();
                                            this.spawn_worker(
                                                &format!("Running `nix profile upgrade {}`...", el),
                                                move |tx| {
                                                    let res = profile_upgrade_packages(
                                                        &cfg,
                                                        &pp,
                                                        Some(&el),
                                                        &mut |ev| {
                                                            let _ =
                                                                tx.send(WorkerMsg::Progress(ev));
                                                        },
                                                    );
                                                    let _ = tx.send(match res {
                                                        Ok(m) => WorkerMsg::Finished {
                                                            ok: true,
                                                            summary: m,
                                                        },
                                                        Err(e) => WorkerMsg::Finished {
                                                            ok: false,
                                                            summary: e,
                                                        },
                                                    });
                                                },
                                                cx,
                                            );
                                        }),
                                    ))
                                })
                                .child(btn_click(
                                    format!("np-rmp-{}", ix),
                                    "Remove",
                                    BtnVariant::Danger,
                                    !can_mutate,
                                    &t,
                                    cx.listener(move |this, _, _, cx| {
                                        this.open_confirm(
                                            "Remove Profile Package",
                                            format!(
                                                "Run `nix profile remove {}` on profile '{}'?",
                                                el_rm, sn_rm
                                            ),
                                            Some(format!(
                                                "Command: nix profile remove --profile {} {}",
                                                pp_rm.display(),
                                                el_rm
                                            )),
                                            "Remove Package",
                                            true,
                                            ConfirmAction::RemoveProfilePackage {
                                                name: sn_rm.clone(),
                                                path: pp_rm.clone(),
                                                element: el_rm.clone(),
                                            },
                                            cx,
                                        );
                                    }),
                                )),
                        )
                }));
        }

        pkgs_panel.into_any_element()
    }

    fn render_nix_profile_history_tab(
        &mut self,
        snap: &crate::nix_profiles::NixProfilesSnapshot,
        can_mutate: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let active_gen_store = snap
            .generations
            .iter()
            .find(|g| g.current)
            .map(|g| g.store_path.clone());
        let old_gen_count = snap.generations.iter().filter(|g| !g.current).count();

        let wipe_panel = panel(&t)
            .child(section_header(
                "Clean Up Old Generations (`nix profile wipe-history`)",
                Some("Remove old generation links so Nix garbage collection can free disk space. Your current generation is always kept."),
                Some(code_pill(format!("{} old generation(s)", old_gen_count), &t).into_any_element()),
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .children(
                        [("", "All Old"), ("7d", "Older than 7d"), ("14d", "Older than 14d"), ("30d", "Older than 30d")]
                            .into_iter()
                            .enumerate()
                            .map(|(ix, (val, lbl))| {
                                let v = val.to_string();
                                let cur = self.nix_profiles.wipe_older.read(cx).text().trim().to_string();
                                btn(
                                    format!("np-wp-pre-{}", ix),
                                    lbl,
                                    if cur == val { BtnVariant::ChipActive } else { BtnVariant::ChipIdle },
                                    false,
                                    &t,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.nix_profiles.wipe_older.update(cx, |i, cx| i.set_text(v.clone(), cx));
                                    cx.notify();
                                }))
                            }),
                    )
                    .child(div().w(px(200.0)).child(self.nix_profiles.wipe_older.clone()))
                    .child(btn_click(
                        "np-wipe",
                        "Wipe History",
                        BtnVariant::Danger,
                        !can_mutate || old_gen_count == 0,
                        &t,
                        cx.listener(|this, _, _, cx| {
                            let Some((name, path, _)) = this.active_managed_profile() else {
                                return;
                            };
                            let od = this.nix_profiles.wipe_older.read(cx).text().trim().to_string();
                            let prompt = if od.is_empty() {
                                format!(
                                    "Remove ALL non-current generations of profile '{}' (current generation preserved)?",
                                    name
                                )
                            } else {
                                format!(
                                    "Remove non-current generations of profile '{}' older than '{}'?",
                                    name, od
                                )
                            };
                            let cmd_str = if od.is_empty() {
                                format!("nix profile wipe-history --profile {}", path.display())
                            } else {
                                format!(
                                    "nix profile wipe-history --profile {} --older-than {}",
                                    path.display(),
                                    od
                                )
                            };
                            this.open_confirm(
                                "Confirm Wipe Profile History",
                                prompt,
                                Some(format!("Command: {}\n\nRemoved generations can no longer be rolled back to.", cmd_str)),
                                "Wipe History",
                                true,
                                ConfirmAction::WipeProfileHistory {
                                    name,
                                    path,
                                    older_than: (!od.is_empty()).then_some(od),
                                },
                                cx,
                            );
                        }),
                    )),
            );

        let timeline_body: AnyElement = if snap.history.is_empty() && snap.generations.is_empty() {
            empty_state(
                "No Profile History Yet",
                "Each time you add, remove, or upgrade packages, Nix creates a new numbered generation you can inspect or roll back to.",
                &t,
            )
            .into_any_element()
        } else if !snap.history.is_empty() {
            let prof_path = snap.selected_path.clone();
            let sel_name = snap.selected_name.clone();
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .children(snap.history.iter().rev().map(|entry| {
                    let g_num = entry.version;
                    let g_sp = entry.store_path.clone();
                    let cur_sp = active_gen_store.clone();
                    let p_sw = prof_path.clone();
                    let s_nm = sel_name.clone();

                    let card = if entry.current {
                        panel_active(&t).p(px(12.0))
                    } else {
                        inset_box(&t)
                    };

                    card.child(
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
                                    .flex_1()
                                    .min_w(px(180.0))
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
                                            .child(format!("Generation {}", entry.version)),
                                    )
                                    .when(entry.current, |d| d.child(badge("CURRENT", BadgeTone::Ok, &t)))
                                    .when(!entry.date.is_empty(), |d| d.child(code_pill(entry.date.clone(), &t)))
                                    .when_some(entry.previous_version, |d, prev| {
                                        d.child(div().text_size(px(11.5)).text_color(t.fg_muted).child(format!("from Gen {}", prev)))
                                    }),
                            )
                            .when(!entry.current, |d| {
                                d.child(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .gap(px(6.0))
                                        .when(!g_sp.is_empty() && cur_sp.is_some(), |d2| {
                                            let a = g_sp.clone();
                                            let b = cur_sp.clone().unwrap_or_default();
                                            d2.child(
                                                btn(format!("np-hdf-{}", g_num), "Diff vs Current", BtnVariant::Secondary, false, &t)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let a2 = a.clone();
                                                        let b2 = b.clone();
                                                        let sub = format!("nix store diff-closures {} {}", a2, b2);
                                                        this.trigger_async_info_modal(
                                                            &format!("Closure Diff: Gen {} → Current", g_num),
                                                            &sub,
                                                            move || diff_system_generations(&a2, &b2),
                                                            cx,
                                                        );
                                                    })),
                                            )
                                        })
                                        .child(btn_click(
                                            format!("np-hsw-{}", g_num),
                                            format!("Switch to Gen {}", g_num),
                                            BtnVariant::Tonal,
                                            !can_mutate,
                                            &t,
                                            cx.listener(move |this, _, _, cx| {
                                                this.open_confirm(
                                                    "Switch Profile Generation",
                                                    format!(
                                                        "Switch profile '{}' to Generation {}?",
                                                        s_nm, g_num
                                                    ),
                                                    Some(format!(
                                                        "Command: nix profile rollback --profile {} --to {}",
                                                        p_sw.display(),
                                                        g_num
                                                    )),
                                                    format!("Switch to Gen {}", g_num),
                                                    false,
                                                    ConfirmAction::RollbackNixProfile {
                                                        name: s_nm.clone(),
                                                        path: p_sw.clone(),
                                                        generation: Some(g_num),
                                                    },
                                                    cx,
                                                );
                                            }),
                                        )),
                                )
                            }),
                    )
                    .when(entry.changes.is_empty(), |d| {
                        d.child(div().text_size(px(11.5)).text_color(t.fg_muted).child("No top-level package changes recorded."))
                    })
                    .children(entry.changes.iter().map(|ch| {
                        let (lbl, tone) = match ch.kind {
                            HistoryChangeKind::Added => ("+ ADDED", BadgeTone::Ok),
                            HistoryChangeKind::Removed => ("− REMOVED", BadgeTone::Err),
                            HistoryChangeKind::Changed => ("↑ UPDATED", BadgeTone::Info),
                            HistoryChangeKind::Info => ("INFO", BadgeTone::Muted),
                        };
                        let text = if ch.target.is_empty() {
                            ch.detail.clone()
                        } else {
                            format!("{}: {}", ch.target, ch.detail)
                        };
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(badge(lbl, tone, &t))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(180.0))
                                    .font_family("JetBrains Mono")
                                    .text_size(px(11.5))
                                    .text_color(t.fg)
                                    .child(text),
                            )
                    }))
                }))
                .into_any_element()
        } else {
            // Fallback if generations exist on disk but `nix profile history` returned empty
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(snap.generations.iter().rev().map(|g| {
                    list_row(&t).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.fg)
                                    .child(format!("Generation {}", g.number)),
                            )
                            .when(g.current, |d| d.child(badge("CURRENT", BadgeTone::Ok, &t)))
                            .child(code_pill(format!("{} pkg(s)", g.package_count), &t))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(t.fg_muted)
                                    .child(g.created_utc.clone()),
                            ),
                    )
                }))
                .into_any_element()
        };

        let raw_btn = (!snap.history_raw.is_empty()).then(|| {
            let raw_copy = snap.history_raw.clone();
            let sub = format!(
                "nix profile history --profile {}",
                snap.selected_path.display()
            );
            btn(
                "np-raw-hist",
                "Raw CLI Output",
                BtnVariant::Secondary,
                false,
                &t,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.active_modal = Some(super::state::ModalState::Info {
                    title: "nix profile history".into(),
                    subtitle: sub.clone(),
                    body: raw_copy.clone(),
                });
                cx.notify();
            }))
            .into_any_element()
        });

        let hist_panel = panel(&t)
            .child(section_header(
                "Generation History (`nix profile history`)",
                Some("Shows every package added, upgraded, or removed in each generation, with one-click rollback"),
                raw_btn,
                &t,
            ))
            .child(timeline_body);

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(hist_panel)
            .child(wipe_panel)
            .into_any_element()
    }

    fn render_nix_profile_diffs_tab(
        &mut self,
        snap: &crate::nix_profiles::NixProfilesSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;

        // Interactive "Compare Any Two Generations" picker
        let mut compare_panel_opt: Option<AnyElement> = None;
        if snap.generations.len() >= 2 {
            let gens = snap.generations.clone();
            let default_from = gens.first().map(|g| g.number);
            let default_to = gens.last().map(|g| g.number);
            let sel_from = self.nix_profiles.compare_from_gen.or(default_from);
            let sel_to = self.nix_profiles.compare_to_gen.or(default_to);

            let can_cmp = sel_from.is_some() && sel_to.is_some() && sel_from != sel_to;
            let from_sp = sel_from
                .and_then(|n| gens.iter().find(|g| g.number == n))
                .map(|g| g.store_path.clone());
            let to_sp = sel_to
                .and_then(|n| gens.iter().find(|g| g.number == n))
                .map(|g| g.store_path.clone());

            compare_panel_opt = Some(
                panel(&t)
                    .child(section_header(
                        "Compare Any Two Generations",
                        Some("Pick a source and target generation to inspect full runtime dependency & disk-size differences"),
                        Some(
                            btn_click(
                                "np-cmp-go",
                                "Compare Selected",
                                BtnVariant::Primary,
                                !can_cmp,
                                &t,
                                cx.listener(move |this, _, _, cx| {
                                    let (Some(a), Some(b), Some(fn_), Some(tn_)) =
                                        (from_sp.clone(), to_sp.clone(), sel_from, sel_to)
                                    else {
                                        return;
                                    };
                                    let sub = format!("nix store diff-closures {} {}", a, b);
                                    this.trigger_async_info_modal(
                                        &format!("Closure Diff: Gen {} → Gen {}", fn_, tn_),
                                        &sub,
                                        move || diff_system_generations(&a, &b),
                                        cx,
                                    );
                                }),
                            )
                            .into_any_element(),
                        ),
                        &t,
                    ))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(eyebrow("FROM GEN", &t).w(px(72.0)).flex_shrink_0())
                                    .children(gens.iter().map(|g| {
                                        let num = g.number;
                                        let active = sel_from == Some(num);
                                        btn(
                                            format!("np-cfrom-{}", num),
                                            format!("Gen {}", num),
                                            if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle },
                                            false,
                                            &t,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.nix_profiles.compare_from_gen = Some(num);
                                            cx.notify();
                                        }))
                                    })),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(eyebrow("TO GEN", &t).w(px(72.0)).flex_shrink_0())
                                    .children(gens.iter().map(|g| {
                                        let num = g.number;
                                        let active = sel_to == Some(num);
                                        btn(
                                            format!("np-cto-{}", num),
                                            if g.current { format!("Gen {} (current)", num) } else { format!("Gen {}", num) },
                                            if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle },
                                            false,
                                            &t,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.nix_profiles.compare_to_gen = Some(num);
                                            cx.notify();
                                        }))
                                    })),
                            ),
                    )
                    .into_any_element(),
            );
        }

        let prof_path = snap.selected_path.clone();
        let prof_name = snap.selected_name.clone();
        let diffs_body: AnyElement = if snap.closure_diffs.is_empty() {
            empty_state(
                "No Closure Differences Between Generations",
                "Closure differences appear once your profile has at least 2 generations with package or dependency changes.",
                &t,
            )
            .into_any_element()
        } else {
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .children(snap.closure_diffs.iter().rev().map(|sec| {
                    inset_box(&t)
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
                                        .text_size(px(13.0))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.fg)
                                        .child(format!(
                                            "Generation {} → Generation {}",
                                            sec.from_version, sec.to_version
                                        )),
                                )
                                .child(code_pill(format!("{} change(s)", sec.lines.len()), &t)),
                        )
                        .children(sec.lines.iter().map(|line| {
                            let color = if line.contains(": ∅ →") || line.contains(": +") {
                                t.ok_fg
                            } else if line.contains("→ ∅") || line.contains(": -") {
                                t.err_fg
                            } else {
                                t.fg
                            };
                            div()
                                .w_full()
                                .min_w_0()
                                .font_family("JetBrains Mono")
                                .text_size(px(11.5))
                                .text_color(color)
                                .child(line.clone())
                        }))
                }))
                .into_any_element()
        };

        let main_diff_panel = panel(&t)
            .child(section_header(
                "Closure Differences (`nix profile diff-closures`)",
                Some("Detailed runtime dependency versions and disk-size deltas between sequential generations"),
                Some(
                    btn("np-raw-diff", "View Full Raw Diff", BtnVariant::Secondary, false, &t)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let pp = prof_path.clone();
                            let sub = format!("nix profile diff-closures --profile {}", pp.display());
                            this.trigger_async_info_modal(
                                &format!("nix profile diff-closures: {}", prof_name),
                                &sub,
                                move || profile_diff_closures(&pp),
                                cx,
                            );
                        }))
                        .into_any_element(),
                ),
                &t,
            ))
            .child(diffs_body);

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .children(compare_panel_opt)
            .child(main_diff_panel)
            .into_any_element()
    }
}
