//! Workspace 5: First-Class Nix Profile Management (`nix_profiles`).

use super::design_system::{
    badge, btn, callout, code_pill, empty_state, kv_row, list_row, loading_state, metric_tile,
    page_header, panel, section_header, split_two_col, BadgeTone, BtnVariant,
};
use super::state::{ConfirmAction, WorkerMsg};
use super::StrataApp;
use crate::history::load_history_for_categories;
use crate::lifecycle::diff_system_generations;
use crate::nix_profiles::{
    compare_nix_profiles, create_nix_profile, detect_profile_package_conflicts,
    discover_nix_profiles, inspect_store_dependencies, list_profile_packages, profile_add_package,
    profile_diff_closures, profile_upgrade_packages, switch_active_nix_profile, ProfileFormat,
};
use crate::schema::is_valid_pkg_attr;
use crate::state::{add_packages, list_packages, load_or_default_manifest};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};
use std::path::PathBuf;

impl StrataApp {
    fn selected_nix_profile_path(&self) -> Option<(String, PathBuf)> {
        let snap = self.nix_profiles.snapshot.as_ref()?;
        let sel = if self.nix_profiles.selected_profile.is_empty() {
            &snap.selected_name
        } else {
            &self.nix_profiles.selected_profile
        };
        snap.profiles
            .iter()
            .find(|p| p.name == *sel)
            .map(|p| (p.name.clone(), p.path.clone()))
    }

    pub(super) fn action_add_profile_package(&mut self, cx: &mut Context<Self>) {
        let Some((name, path)) = self.selected_nix_profile_path() else {
            self.set_status(
                false,
                "Create or select a Nix profile before installing packages into it.",
                cx,
            );
            return;
        };
        let raw = self.nix_profiles.pkg_add.read(cx).text().trim().to_string();
        if raw.is_empty() {
            self.set_status(false, "Enter a nixpkgs attribute or flake installable.", cx);
            return;
        }
        self.nix_profiles.pkg_add.update(cx, |i, cx| i.clear(cx));
        let cfg = self.cfg.clone();
        self.spawn_worker(
            &format!("Installing '{}' into profile '{}'...", raw, name),
            move |tx| {
                let res = profile_add_package(&cfg, &path, &raw, &mut |ev| {
                    let _ = tx.send(WorkerMsg::Progress(ev));
                });
                let _ = tx.send(match res {
                    Ok(m) => WorkerMsg::Finished { ok: true, summary: m },
                    Err(e) => WorkerMsg::Finished { ok: false, summary: e },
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

        let hdr_actions = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .child(
                btn("np-refresh", "Refresh Profiles", BtnVariant::Tonal, self.nix_profiles.loading, &t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.trigger_async_nix_profiles(
                            Some("Refreshed Nix profiles and generations."),
                            cx,
                        );
                    })),
            )
            .child(
                btn("np-compare", "Compare Profiles", BtnVariant::Tonal, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        let profiles = discover_nix_profiles();
                        if profiles.len() < 2 {
                            this.set_status(
                                false,
                                "Create at least two user Nix profiles to compare installed packages.",
                                cx,
                            );
                            return;
                        }
                        let sel = this.nix_profiles.selected_profile.clone();
                        let left = profiles
                            .iter()
                            .find(|p| p.name == sel)
                            .or_else(|| profiles.iter().find(|p| p.is_active))
                            .unwrap_or(&profiles[0])
                            .clone();
                        let Some(right) = profiles.iter().find(|p| p.name != left.name).cloned()
                        else {
                            return;
                        };
                        let (l_name, r_name) = (left.name.clone(), right.name.clone());
                        let (l_path, r_path) = (left.path.clone(), right.path.clone());
                        this.trigger_async_info_modal(
                            &format!("Nix Profile Comparison · {} vs {}", l_name, r_name),
                            &format!(
                                "{} ({}) vs {} ({})",
                                l_name, left.package_count, r_name, right.package_count
                            ),
                            move || {
                                let l_pkgs = list_profile_packages(&l_path).unwrap_or_default();
                                let r_pkgs = list_profile_packages(&r_path).unwrap_or_default();
                                let items = compare_nix_profiles(&l_pkgs, &r_pkgs);
                                if items.is_empty() {
                                    return Ok("Both Nix profiles are currently empty.".into());
                                }
                                let mut only_l = Vec::new();
                                let mut only_r = Vec::new();
                                let mut changed = Vec::new();
                                let mut same = Vec::new();
                                for it in items {
                                    match it.status {
                                        "only_left" => only_l.push(format!("  - {} ({})", it.element_name, it.left_detail)),
                                        "only_right" => only_r.push(format!("  + {} ({})", it.element_name, it.right_detail)),
                                        "changed" => changed.push(format!("  ~ {} : {} -> {}", it.element_name, it.left_detail, it.right_detail)),
                                        _ => same.push(format!("  = {} ({})", it.element_name, it.left_detail)),
                                    }
                                }
                                let mut out = format!(
                                    "Comparing '{}' ({} pkg(s)) against '{}' ({} pkg(s))\n\n",
                                    l_name,
                                    l_pkgs.len(),
                                    r_name,
                                    r_pkgs.len()
                                );
                                if !only_l.is_empty() {
                                    out.push_str(&format!("Only in {} ({}):\n{}\n\n", l_name, only_l.len(), only_l.join("\n")));
                                }
                                if !only_r.is_empty() {
                                    out.push_str(&format!("Only in {} ({}):\n{}\n\n", r_name, only_r.len(), only_r.join("\n")));
                                }
                                if !changed.is_empty() {
                                    out.push_str(&format!("Different versions/store paths ({}):\n{}\n\n", changed.len(), changed.join("\n")));
                                }
                                if !same.is_empty() {
                                    out.push_str(&format!("Identical in both ({}):\n{}\n", same.len(), same.join("\n")));
                                }
                                Ok(out)
                            },
                            cx,
                        );
                    }),
                ),
            )
            .child(
                btn("np-diff", "Closure History Diff", BtnVariant::Tonal, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        let Some((name, path)) = this.selected_nix_profile_path() else {
                            this.set_status(
                                false,
                                "Select a Nix profile first to view closure history.",
                                cx,
                            );
                            return;
                        };
                        let sub = format!("nix profile diff-closures --profile {}", path.display());
                        this.trigger_async_info_modal(
                            &format!("Nix Profile Closure Diff: {}", name),
                            &sub,
                            move || profile_diff_closures(&path),
                            cx,
                        );
                    }),
                ),
            )
            .child(
                btn("np-upg-all", "Upgrade All Packages", BtnVariant::Primary, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        let Some((name, path)) = this.selected_nix_profile_path() else {
                            this.set_status(
                                false,
                                "Select a Nix profile first before upgrading.",
                                cx,
                            );
                            return;
                        };
                        this.open_confirm(
                            "Upgrade Profile Packages",
                            format!("Upgrade all unlocked flake packages in Nix profile '{}'?", name),
                            None,
                            "Upgrade All",
                            false,
                            ConfirmAction::UpgradeAllProfilePackages { name, path },
                            cx,
                        );
                    }),
                ),
            )
            .into_any_element();

        let Some(snap) = self.nix_profiles.snapshot.clone() else {
            return div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(page_header(
                    "Nix Profiles",
                    "Manage user Nix profiles, installed profile packages, generation rollbacks, closure diffs, and Nix environment health.",
                    Some(hdr_actions),
                    &t,
                ))
                .child(loading_state("Discovering Nix profiles, generations, and packages...", &t))
                .into_any_element();
        };

        let selected_name = if self.nix_profiles.selected_profile.is_empty()
            || !snap.profiles.iter().any(|p| p.name == self.nix_profiles.selected_profile)
        {
            snap.selected_name.clone()
        } else {
            self.nix_profiles.selected_profile.clone()
        };

        let active_prof = snap.profiles.iter().find(|p| p.is_active);
        let broken_n = snap
            .profiles
            .iter()
            .filter(|p| p.format == ProfileFormat::Broken)
            .count();

        let summary_row = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(12.0))
            .child(metric_tile(
                "ACTIVE PROFILE",
                active_prof.map(|p| p.name.clone()).unwrap_or_else(|| "none".into()),
                snap.env_info
                    .active_link_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "~/.nix-profile".into()),
                if active_prof.is_some() { BadgeTone::Ok } else { BadgeTone::Muted },
                &t,
            ))
            .child(metric_tile(
                "PROFILES",
                snap.profiles.len().to_string(),
                if broken_n > 0 { "Broken profile detected" } else { "Under user profiles dir" },
                if broken_n > 0 { BadgeTone::Err } else { BadgeTone::Info },
                &t,
            ))
            .child(metric_tile(
                "PROFILE PACKAGES",
                snap.packages.len().to_string(),
                if selected_name.is_empty() {
                    "No profile selected".to_string()
                } else {
                    selected_name.clone()
                },
                BadgeTone::Muted,
                &t,
            ))
            .child(metric_tile(
                "GENERATIONS",
                snap.generations.len().to_string(),
                "Versioned rollback links",
                BadgeTone::Muted,
                &t,
            ))
            .child(metric_tile(
                "NIX DAEMON",
                if snap.env_info.daemon_socket_present { "Online" } else { "Direct" },
                snap.env_info.nix_version.clone(),
                if snap.env_info.daemon_socket_present { BadgeTone::Ok } else { BadgeTone::Warn },
                &t,
            ));

        // Left: Profiles Inventory + Creation
        let profiles_body: AnyElement = if snap.profiles.is_empty() {
            empty_state(
                "No User Nix Profiles Found",
                "Create a new Nix profile above (optionally with an initial package like 'hello' or 'ripgrep').",
                &t,
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(snap.profiles.iter().enumerate().map(|(ix, p)| {
                    let is_sel = p.name == selected_name;
                    let n_ins = p.name.clone();
                    let n_act = p.name.clone();
                    let n_del = p.name.clone();
                    let gen_c = p.generation_count;
                    let gen_txt = p
                        .current_generation
                        .map(|g| format!("Gen {}", g))
                        .unwrap_or_else(|| "No gen".into());
                    let mut sub = format!(
                        "{} · {} pkg(s) · {} generation(s) · {}",
                        gen_txt, p.package_count, p.generation_count, p.modified_utc
                    );
                    if !p.issues.is_empty() {
                        sub = format!("{} — {}", sub, p.issues.join("; "));
                    }
                    let row = list_row(&t).when(is_sel, |d| {
                        d.bg(t.panel_bg).border_color(t.primary)
                    });
                    row.child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(code_pill(p.name.clone(), &t))
                                    .when(p.is_active, |d| d.child(badge("ACTIVE", BadgeTone::Ok, &t)))
                                    .when(is_sel, |d| d.child(badge("SELECTED", BadgeTone::Info, &t)))
                                    .child(badge(
                                        p.format.label(),
                                        if p.format == ProfileFormat::Broken {
                                            BadgeTone::Err
                                        } else {
                                            BadgeTone::Info
                                        },
                                        &t,
                                    )),
                            )
                            .child(div().text_size(px(11.5)).text_color(t.fg_muted).child(sub)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.0))
                            .when(!is_sel, |d| {
                                d.child(
                                    btn(format!("np-ins-{}", ix), "Inspect", BtnVariant::Tonal, false, &t)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.nix_profiles.selected_profile = n_ins.clone();
                                            this.trigger_async_nix_profiles(None, cx);
                                        })),
                                )
                            })
                            .when(!p.is_active && p.format != ProfileFormat::Broken, |d| {
                                d.child(
                                    btn(format!("np-act-{}", ix), "Set Active", BtnVariant::Primary, false, &t)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let cfg = this.cfg.clone();
                                            let nm = n_act.clone();
                                            this.run_action(
                                                &format!("Switching active Nix profile to '{}'...", nm),
                                                None,
                                                true,
                                                move || switch_active_nix_profile(&cfg, &nm),
                                                cx,
                                            );
                                        })),
                                )
                            })
                            .when(!p.is_active, |d| {
                                d.child(
                                    btn(format!("np-del-{}", ix), "Delete", BtnVariant::Danger, false, &t)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_confirm(
                                                "Delete Nix Profile",
                                                format!(
                                                    "Safely delete Nix profile '{}' and its {} generation symlink(s)?",
                                                    n_del, gen_c
                                                ),
                                                None,
                                                "Delete Profile",
                                                true,
                                                ConfirmAction::DeleteNixProfile { name: n_del.clone() },
                                                cx,
                                            );
                                        })),
                                )
                            }),
                    )
                }))
                .into_any_element()
        };

        let left_col = panel(&t)
            .child(section_header(
                "User Nix Profiles",
                Some("Create, select, activate (~/.nix-profile), or safely delete Nix profiles"),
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
                    .child(div().w(px(160.0)).child(self.nix_profiles.create_name.clone()))
                    .child(div().flex_1().min_w(px(160.0)).child(self.nix_profiles.create_pkg.clone()))
                    .child(
                        btn("np-create", "Create Profile", BtnVariant::Primary, false, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let name = this.nix_profiles.create_name.read(cx).text().trim().to_string();
                                let starter = this.nix_profiles.create_pkg.read(cx).text().trim().to_string();
                                if name.is_empty() {
                                    this.set_status(false, "Enter a name for the new Nix profile.", cx);
                                    return;
                                }
                                this.nix_profiles.selected_profile = name.clone();
                                this.nix_profiles.create_name.update(cx, |i, cx| i.clear(cx));
                                this.nix_profiles.create_pkg.update(cx, |i, cx| i.clear(cx));
                                let cfg = this.cfg.clone();
                                this.spawn_worker(
                                    &format!("Creating Nix profile '{}'...", name),
                                    move |tx| {
                                        let starter_opt = if starter.is_empty() { None } else { Some(starter.as_str()) };
                                        let res = create_nix_profile(&cfg, &name, starter_opt, &mut |ev| {
                                            let _ = tx.send(WorkerMsg::Progress(ev));
                                        });
                                        let _ = tx.send(match res {
                                            Ok(m) => WorkerMsg::Finished { ok: true, summary: m },
                                            Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                                        });
                                    },
                                    cx,
                                );
                            })),
                    ),
            )
            .child(profiles_body);

        // Right: Nix Environment + Consistency Diagnostics
        let active_link_str = snap
            .env_info
            .active_link_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "unavailable".into());
        let active_tgt_str = snap
            .env_info
            .active_link_target
            .clone()
            .unwrap_or_else(|| "(not linked)".into());

        let env_panel = panel(&t)
            .child(section_header(
                "Nix Environment",
                Some("Active symlink target, profile directory & daemon state"),
                None,
                &t,
            ))
            .children(
                [
                    ("Nix Version", snap.env_info.nix_version.clone()),
                    ("Profiles Dir", snap.env_info.profiles_dir.display().to_string()),
                    ("Active Link", active_link_str),
                    ("Link Target", active_tgt_str),
                    (
                        "Flakes",
                        if snap.env_info.flakes_enabled {
                            "Enabled".into()
                        } else {
                            "Disabled".into()
                        },
                    ),
                ]
                .into_iter()
                .map(|(k, v)| {
                    kv_row(
                        k,
                        div()
                            .font_family("JetBrains Mono")
                            .text_size(px(11.5))
                            .text_color(t.fg)
                            .child(v)
                            .into_any_element(),
                        &t,
                    )
                }),
            );

        let has_profile_issue = snap.diagnostics.iter().any(|c| c.status != "ok");
        let sel_profile_entry = snap.profiles.iter().find(|p| p.name == selected_name).cloned();

        let diag_panel = panel(&t)
            .child(section_header(
                "Profile Consistency & Diagnostics",
                Some("Symlink integrity, manifest format, and daemon checks"),
                None,
                &t,
            ))
            .children(snap.diagnostics.iter().map(|chk| {
                list_row(&t).child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(badge(
                            chk.status.to_ascii_uppercase(),
                            BadgeTone::from_status(chk.status),
                            &t,
                        ))
                        .child(code_pill(chk.name.clone(), &t))
                        .child(div().flex_1().text_size(px(11.5)).text_color(t.fg_muted).child(chk.detail.clone())),
                )
            }))
            .when(has_profile_issue, |d| {
                d.when_some(sel_profile_entry.clone(), |d, sp| {
                    let rn = sp.name.clone();
                    let rp = sp.path.clone();
                    d.child(
                        btn(
                            "np-recover-sel",
                            "Recover Selected Profile (Rollback Previous)",
                            BtnVariant::Danger,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_confirm(
                                "Recover Nix Profile",
                                format!("Roll back Nix profile '{}' to its previous generation?", rn),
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
                        })),
                    )
                })
            });

        let right_col = div().flex().flex_col().gap(px(12.0)).child(env_panel).child(diag_panel);

        // Selected Profile Packages Panel
        let declared_pkgs = list_packages(&load_or_default_manifest(&self.cfg));
        let conflicts = detect_profile_package_conflicts(&snap.packages, &declared_pkgs);
        let filter_q = self.nix_profiles.pkg_filter.read(cx).text().trim().to_ascii_lowercase();
        let filtered_pkgs: Vec<_> = snap
            .packages
            .iter()
            .filter(|pkg| {
                filter_q.is_empty()
                    || pkg.element_name.to_ascii_lowercase().contains(&filter_q)
                    || pkg.attr_path.to_ascii_lowercase().contains(&filter_q)
                    || pkg.version.to_ascii_lowercase().contains(&filter_q)
            })
            .collect();

        let sel_prof_path = sel_profile_entry.as_ref().map(|p| p.path.clone());

        let mut pkgs_panel = panel(&t)
            .child(section_header(
                "Packages in Selected Profile",
                Some("Install nixpkgs attributes or flake installables, inspect dependencies, upgrade, or promote to manifest.json"),
                Some(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(code_pill(
                            if selected_name.is_empty() { "none".into() } else { selected_name.clone() },
                            &t,
                        ))
                        .child(
                            btn("np-open-sys", "System Packages →", BtnVariant::Tonal, false, &t)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.switch_to_page("packages", cx);
                                })),
                        )
                        .into_any_element(),
                ),
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w(px(240.0)).child(self.nix_profiles.pkg_add.clone()))
                    .child(
                        btn("np-pkg-add", "Install to Profile", BtnVariant::Primary, false, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.action_add_profile_package(cx);
                            })),
                    )
                    .child(div().w(px(200.0)).child(self.nix_profiles.pkg_filter.clone())),
            );

        if !conflicts.is_empty() {
            let body = conflicts
                .iter()
                .take(6)
                .map(|c| format!("• {}: {}", c.package, c.detail))
                .collect::<Vec<_>>()
                .join("\n");
            pkgs_panel = pkgs_panel.child(callout(
                BadgeTone::Warn,
                format!("Package Overlap & Conflict Detection ({})", conflicts.len()),
                body,
                Some(
                    btn("np-rev-man", "Review Manifest →", BtnVariant::Tonal, false, &t)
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
                "No Packages in Selected Profile",
                "Install a nixpkgs attribute or flake installable above.",
                &t,
            ));
        } else if filtered_pkgs.is_empty() {
            pkgs_panel = pkgs_panel.child(empty_state(
                "No Matching Profile Packages",
                "Clear the filter box to inspect all packages in this profile.",
                &t,
            ));
        } else if let Some(prof_path) = sel_prof_path.clone() {
            pkgs_panel = pkgs_panel.children(filtered_pkgs.into_iter().enumerate().map(|(ix, pkg)| {
                let first_sp = pkg.store_paths.first().cloned();
                let el_deps = pkg.element_name.clone();
                let promo_attr = pkg
                    .attr_path
                    .strip_prefix("legacyPackages.x86_64-linux.")
                    .or_else(|| pkg.attr_path.strip_prefix("packages.x86_64-linux."))
                    .unwrap_or(&pkg.element_name)
                    .to_string();
                let can_promo = is_valid_pkg_attr(&promo_attr);
                let pp_upg = prof_path.clone();
                let el_upg = pkg.element_name.clone();
                let pp_rm = prof_path.clone();
                let el_rm = pkg.element_name.clone();
                let sn_rm = selected_name.clone();
                let src_line = format!(
                    "{}{}",
                    if pkg.attr_path.is_empty() {
                        "(direct store path)"
                    } else {
                        pkg.attr_path.as_str()
                    },
                    if pkg.original_url.is_empty() {
                        String::new()
                    } else {
                        format!(" · {}", pkg.original_url)
                    }
                );
                list_row(&t)
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(code_pill(pkg.element_name.clone(), &t))
                                    .when(!pkg.version.is_empty(), |d| {
                                        d.child(badge(format!("v{}", pkg.version), BadgeTone::Info, &t))
                                    })
                                    .child(badge(
                                        if pkg.active { "ACTIVE" } else { "INACTIVE" },
                                        if pkg.active { BadgeTone::Ok } else { BadgeTone::Warn },
                                        &t,
                                    ))
                                    .child(code_pill(format!("prio {}", pkg.priority), &t)),
                            )
                            .child(div().text_size(px(11.5)).text_color(t.fg_muted).child(src_line)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.0))
                            .when_some(first_sp, |d, sp| {
                                d.child(
                                    btn(format!("np-deps-{}", ix), "Deps", BtnVariant::Secondary, false, &t)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let s2 = sp.clone();
                                            let s_sub = s2.clone();
                                            let e2 = el_deps.clone();
                                            this.trigger_async_info_modal(
                                                &format!("Runtime Dependencies: {}", e2),
                                                &s_sub,
                                                move || {
                                                    let refs = inspect_store_dependencies(&s2)?;
                                                    Ok(if refs.is_empty() {
                                                        "(No direct Nix store references.)".into()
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
                                        })),
                                )
                            })
                            .when(can_promo, |d| {
                                let pa = promo_attr.clone();
                                d.child(
                                    btn(format!("np-prom-{}", ix), "Promote to System", BtnVariant::Tonal, false, &t)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let cfg = this.cfg.clone();
                                            let a = pa.clone();
                                            this.run_save(None, move || add_packages(&cfg, &[a]), cx);
                                        })),
                                )
                            })
                            .child(
                                btn(format!("np-upg-{}", ix), "Upgrade", BtnVariant::Tonal, false, &t)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let cfg = this.cfg.clone();
                                        let pp = pp_upg.clone();
                                        let el = el_upg.clone();
                                        this.spawn_worker(
                                            &format!("Upgrading '{}' in Nix profile...", el),
                                            move |tx| {
                                                let res = profile_upgrade_packages(&cfg, &pp, Some(&el), &mut |ev| {
                                                    let _ = tx.send(WorkerMsg::Progress(ev));
                                                });
                                                let _ = tx.send(match res {
                                                    Ok(m) => WorkerMsg::Finished { ok: true, summary: m },
                                                    Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                                                });
                                            },
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                btn(format!("np-rmp-{}", ix), "Remove", BtnVariant::Danger, false, &t)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_confirm(
                                            "Remove Profile Package",
                                            format!("Remove '{}' from Nix profile '{}'?", el_rm, sn_rm),
                                            None,
                                            "Remove Package",
                                            true,
                                            ConfirmAction::RemoveProfilePackage {
                                                name: sn_rm.clone(),
                                                path: pp_rm.clone(),
                                                element: el_rm.clone(),
                                            },
                                            cx,
                                        );
                                    })),
                            ),
                    )
            }));
        }

        // 4. Profile Generations & Rollback
        let gen_hdr_right = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(div().w(px(210.0)).child(self.nix_profiles.wipe_older.clone()))
            .child(
                btn("np-wipe", "Wipe Old History", BtnVariant::Danger, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        let Some((name, path)) = this.selected_nix_profile_path() else {
                            this.set_status(false, "Select a Nix profile first.", cx);
                            return;
                        };
                        let od = this.nix_profiles.wipe_older.read(cx).text().trim().to_string();
                        let prompt = if od.is_empty() {
                            format!(
                                "Delete ALL non-current generations of Nix profile '{}' (current generation preserved)?",
                                name
                            )
                        } else {
                            format!(
                                "Delete non-current generations of Nix profile '{}' older than '{}'?",
                                name, od
                            )
                        };
                        this.open_confirm(
                            "Wipe Nix Profile History",
                            prompt,
                            None,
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
                ),
            )
            .child(
                btn("np-rb-prev", "Rollback Previous", BtnVariant::Danger, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        let Some((name, path)) = this.selected_nix_profile_path() else {
                            this.set_status(false, "Select a Nix profile first.", cx);
                            return;
                        };
                        this.open_confirm(
                            "Rollback Nix Profile",
                            format!("Roll back Nix profile '{}' to its previous generation?", name),
                            None,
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
                ),
            )
            .into_any_element();

        let active_gen_store = snap
            .generations
            .iter()
            .find(|g| g.current)
            .map(|g| g.store_path.clone());

        let gens_body: AnyElement = if snap.generations.is_empty() {
            empty_state(
                "No Profile Generations",
                "Generations appear once packages are added or upgraded in the selected Nix profile.",
                &t,
            )
            .into_any_element()
        } else if let Some(prof_path) = sel_prof_path {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(snap.generations.iter().rev().map(|g| {
                    let g_num = g.number;
                    let g_sp = g.store_path.clone();
                    let cur_sp = active_gen_store.clone();
                    let p_sw = prof_path.clone();
                    list_row(&t)
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .w(px(72.0))
                                        .text_size(px(12.5))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.fg)
                                        .child(format!("Gen {}", g.number)),
                                )
                                .when(g.current, |d| d.child(badge("CURRENT", BadgeTone::Ok, &t)))
                                .child(code_pill(format!("{} pkg(s)", g.package_count), &t))
                                .child(div().text_size(px(11.5)).text_color(t.fg_muted).child(g.created_utc.clone()))
                                .child(div().font_family("JetBrains Mono").text_size(px(11.0)).text_color(t.fg_muted).child(g.store_path.clone())),
                        )
                        .when(!g.current, |d| d)
                        .child({
                            if g.current {
                                div().into_any_element()
                            } else {
                                let mut row_acts = div().flex().flex_row().gap(px(6.0));
                                if let Some(cs) = cur_sp {
                                    let gs = g_sp.clone();
                                    row_acts = row_acts.child(
                                        btn(format!("np-gdf-{}", g_num), "Diff vs Current", BtnVariant::Secondary, false, &t)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let a = gs.clone();
                                                let b = cs.clone();
                                                let sub = format!("nix store diff-closures {} {}", a, b);
                                                this.trigger_async_info_modal(
                                                    &format!("Profile Generation {} → Current Diff", g_num),
                                                    &sub,
                                                    move || diff_system_generations(&a, &b),
                                                    cx,
                                                );
                                            })),
                                    );
                                }
                                let sel_for_cb = selected_name.clone();
                                row_acts
                                    .child(
                                        btn(format!("np-gsw-{}", g_num), "Switch", BtnVariant::Tonal, false, &t)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_confirm(
                                                    "Switch Nix Profile Generation",
                                                    format!("Switch Nix profile to generation {}?", g_num),
                                                    None,
                                                    "Switch Generation",
                                                    true,
                                                    ConfirmAction::RollbackNixProfile {
                                                        name: sel_for_cb.clone(),
                                                        path: p_sw.clone(),
                                                        generation: Some(g_num),
                                                    },
                                                    cx,
                                                );
                                            })),
                                    )
                                    .into_any_element()
                            }
                        })
                }))
                .into_any_element()
        } else {
            div().into_any_element()
        };

        let gens_panel = panel(&t)
            .child(section_header(
                "Profile Generations & Rollback",
                Some("Switch to previous profile generations, compare store closures, or prune obsolete history"),
                Some(gen_hdr_right),
                &t,
            ))
            .child(gens_body);

        let mut hist_panel = panel(&t).child(section_header(
            "Recent Nix Profile Operations",
            None,
            Some(
                btn(
                    "np-hist-tog",
                    if self.nix_profiles.show_history { "Hide" } else { "Show" },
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
            let recs = load_history_for_categories(&["nix_profiles"], 10);
            if recs.is_empty() {
                hist_panel = hist_panel.child(div().text_size(px(12.0)).text_color(t.fg_muted).child(
                    "No Nix profile operations recorded yet in this session.",
                ));
            } else {
                hist_panel = hist_panel.children(recs.into_iter().map(|r| {
                    list_row(&t).child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(badge(if r.ok { "OK" } else { "ERR" }, if r.ok { BadgeTone::Ok } else { BadgeTone::Err }, &t))
                            .child(div().text_size(px(11.0)).text_color(t.fg_muted).child(r.timestamp_utc))
                            .child(div().text_size(px(12.0)).text_color(t.fg).child(r.summary)),
                    )
                }));
            }
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "Nix Profiles",
                "Manage user Nix profiles, installed profile packages, generation rollbacks, closure diffs, and Nix environment health.",
                Some(hdr_actions),
                &t,
            ))
            .child(summary_row)
            .child(split_two_col(left_col.into_any_element(), right_col.into_any_element()))
            .child(pkgs_panel)
            .child(gens_panel)
            .child(hist_panel)
            .into_any_element()
    }
}
