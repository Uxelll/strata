//! Apps (`packages`): installed declarations and software discovery.

use super::design_system::{
    btn, btn_click, card, checkbox_row, code_inline, icon, notice, row, row_text, rows_card,
    section_title, segment, segmented_bar, status_badge, status_text, BadgeTone, BtnVariant,
};
use super::state::{ConfirmAction, PathTarget};
use super::software::{FEATURED, PICKS};
use super::StrataApp;
use crate::devenv::{default_projects_dir, scan_projects_dir, write_devenv_files};
use crate::lifecycle::{check_flake_inputs, update_flake_inputs};
use crate::packages::{
    builtin_package_group, compute_package_sync_for_config, install_flatpak_app,
    redundant_builtin_packages, PackageSyncReport, PackageSyncState, PackageVerifyInfo,
    VerifyStatus,
};
use crate::state::{add_packages, list_packages, parse_package_input, remove_packages, set_feature};
use gpui::{div, prelude::*, px, AnyElement, ClipboardItem, Context, Div, FontWeight, Window};
use std::collections::{HashMap, HashSet};

fn sorted_declared_packages(declared: &[String], sort_asc: bool) -> Vec<String> {
    let mut out = declared.to_vec();
    out.sort_by_cached_key(|name| (name.to_ascii_lowercase(), name.clone()));
    if !sort_asc {
        out.reverse();
    }
    out
}

fn package_description_for(
    pkg: &str,
    verify_cache: &HashMap<String, PackageVerifyInfo>,
) -> Option<String> {
    let description = &verify_cache.get(pkg)?.description;
    (!description.trim().is_empty()).then(|| description.clone())
}

impl StrataApp {
    pub(super) fn refresh_packages_state(&mut self) {
        let doc = self.cached_doc();
        let declared_set: HashSet<String> = list_packages(&doc).into_iter().collect();
        self.packages.selected.retain(|p| declared_set.contains(p));
        self.packages
            .verify_cache
            .retain(|p, _| declared_set.contains(p));
        self.packages.nixpkgs_pill = check_flake_inputs(&self.cfg)
            .ok()
            .and_then(|v| {
                v.into_iter()
                    .find(|i| i.name == "nixpkgs")
                    .map(|i| format!("{}: {} ({}d ago)", i.name, i.short_rev, i.age_days))
            })
            .unwrap_or_else(|| "nixpkgs: locked".into());
    }

    pub(super) fn action_add_declared_packages(&mut self, cx: &mut Context<Self>) {
        let raw = self.packages.add_input.read(cx).text().to_string();
        let items = parse_package_input(&raw);
        let cfg = self.cfg.clone();
        let clr = Some(self.packages.add_input.clone());
        self.run_save(clr, move || add_packages(&cfg, &items), cx);
    }

    pub(super) fn render_page_packages(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let doc = self.cached_doc();
        let all_pkgs = list_packages(&doc);
        let declared_set: HashSet<String> = all_pkgs.iter().cloned().collect();
        let sync = self
            .cached_shell
            .as_ref()
            .map(|s| s.pkg_sync.clone())
            .unwrap_or_else(|| compute_package_sync_for_config(&self.cfg, &doc));
        if let Some(app) = &self.packages.detail {
            return self.store_details(
                app,
                builtin_package_group(&doc, &app.hit.attr).is_some(),
                declared_set.contains(&app.hit.attr).then(|| sync.state_for(&app.hit.attr)),
                cx,
            );
        }
        let overlap_set: HashSet<String> = redundant_builtin_packages(&doc, &all_pkgs)
            .into_iter()
            .collect();

        let tab_bar = segmented_bar(&t)
            .child(
                segment(
                    "pkg-tab-installed",
                    format!("Installed · {}", all_pkgs.len()),
                    self.packages.tab == 0,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.packages.tab = 0;
                    cx.notify();
                })),
            )
            .child(
                segment(
                    "pkg-tab-discover",
                    "Discover",
                    self.packages.tab == 1,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.packages.tab = 1;
                    cx.notify();
                })),
            )
            .child(
                segment(
                    "pkg-tab-sources",
                    "Sources",
                    self.packages.tab == 2,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.packages.tab = 2;
                    cx.notify();
                })),
            )
            .child(
                segment(
                    "pkg-tab-devenv",
                    "Dev Envs",
                    self.packages.tab == 3,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.packages.tab = 3;
                    if this.packages.devenv_projects.is_none() {
                        this.packages.devenv_projects = Some(
                            default_projects_dir()
                                .map(|d| scan_projects_dir(&d))
                                .unwrap_or_default(),
                        );
                    }
                    cx.notify();
                })),
            );

        let toolbar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .child(btn_click(
                "pkg-verify",
                if self.packages.verify_loading {
                    "Verifying…"
                } else {
                    "Verify names"
                },
                BtnVariant::Regular,
                self.packages.verify_loading,
                &t,
                cx.listener(|this, _, _, cx| {
                    this.trigger_async_package_verify(cx);
                }),
            ))
            .child(
                btn("pkg-import", "Import…", BtnVariant::Flat, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.prompt_open_path(
                            "Import Package List (.txt, JSON Array, or manifest.json)",
                            PathTarget::ImportPackages,
                            cx,
                        );
                    }),
                ),
            )
            .child(
                btn("pkg-export", "Export…", BtnVariant::Flat, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.prompt_save_path(
                            "Export Declared Packages (.txt or .json)",
                            "strata-packages.txt",
                            PathTarget::ExportPackages,
                            cx,
                        );
                    }),
                ),
            )
            .when(sync.has_baseline && sync.pending_count() > 0, |d| {
                d.child(
                    btn(
                        "pkg-rebuild",
                        "Review updates",
                        BtnVariant::Suggested,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.switch_to_page("lifecycle", cx);
                    })),
                )
            });

        let top = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(tab_bar)
            .child(toolbar);

        let body = if self.packages.tab == 0 {
            self.render_packages_installed(all_pkgs, doc, sync, overlap_set, cx)
        } else if self.packages.tab == 1 {
            self.render_packages_discover(doc, &declared_set, cx)
        } else if self.packages.tab == 2 {
            self.render_packages_sources(doc, cx)
        } else {
            self.render_packages_devenv(cx)
        };

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(top)
            .child(body)
            .into_any_element()
    }

    fn render_packages_installed(
        &mut self,
        all_pkgs: Vec<String>,
        _doc: crate::json::JsonValue,
        sync: PackageSyncReport,
        overlap_set: HashSet<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let filter_txt = self
            .packages
            .filter_input
            .read(cx)
            .text()
            .trim()
            .to_ascii_lowercase();
        let ordered = sorted_declared_packages(&all_pkgs, self.packages.sort_asc);
        let visible_pkgs: Vec<String> = ordered
            .into_iter()
            .filter(|pkg| {
                if filter_txt.is_empty() {
                    return true;
                }
                pkg.to_ascii_lowercase().contains(&filter_txt)
                    || package_description_for(pkg, &self.packages.verify_cache)
                        .is_some_and(|d| d.to_ascii_lowercase().contains(&filter_txt))
            })
            .collect();

        let invalid_pkgs: Vec<String> = sorted_declared_packages(&all_pkgs, true)
            .into_iter()
            .filter(|p| {
                self.packages
                    .verify_cache
                    .get(p)
                    .is_some_and(|i| i.status.is_issue())
            })
            .collect();

        let all_vis_selected = !visible_pkgs.is_empty()
            && visible_pkgs
                .iter()
                .all(|p| self.packages.selected.contains(p));
        let vis_clone = visible_pkgs.clone();
        let sel_count = self.packages.selected.len();

        let mut pkg_rows: Vec<Div> = Vec::new();
        if visible_pkgs.is_empty() {
            pkg_rows.push(
                row(&t)
                    .child(icon(
                        if all_pkgs.is_empty() { "apps" } else { "search" },
                        16.0,
                        t.fg_muted,
                    ))
                    .child(row_text(
                        if all_pkgs.is_empty() {
                            "No apps added yet"
                        } else {
                            "No matching apps"
                        },
                        if all_pkgs.is_empty() {
                            "Use Discover or add an exact package name below."
                        } else {
                            "Try a different name or clear the filter."
                        },
                        &t,
                    )),
            );
        } else {
            for (ix, pkg) in visible_pkgs.into_iter().enumerate() {
                let checked = self.packages.selected.contains(&pkg);
                let pkg_chk = pkg.clone();
                let pkg_rm = pkg.clone();
                let sync_badge = match sync.state_for(&pkg) {
                    PackageSyncState::Active => status_badge("Active", BadgeTone::Ok, &t),
                    PackageSyncState::PendingAdd => {
                        status_badge("Pending rebuild", BadgeTone::Warn, &t)
                    }
                    PackageSyncState::DeclaredOnly => {
                        status_badge("Declared", BadgeTone::Info, &t)
                    }
                };
                let verify_badge = self.packages.verify_cache.get(&pkg).map(|vi| {
                    let (lbl, tone) = match vi.status {
                        VerifyStatus::Verified => (
                            if vi.version.is_empty() {
                                "Verified".into()
                            } else {
                                format!("Verified v{}", vi.version)
                            },
                            BadgeTone::Ok,
                        ),
                        VerifyStatus::Broken => {
                            (VerifyStatus::Broken.label().into(), BadgeTone::Warn)
                        }
                        VerifyStatus::NotDerivation => {
                            (VerifyStatus::NotDerivation.label().into(), BadgeTone::Err)
                        }
                        VerifyStatus::NotFound => {
                            (VerifyStatus::NotFound.label().into(), BadgeTone::Err)
                        }
                    };
                    status_badge(lbl, tone, &t)
                });
                let desc = package_description_for(&pkg, &self.packages.verify_cache);
                let mut tags = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_family("JetBrains Mono")
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.fg)
                            .child(pkg.clone()),
                    )
                    .child(sync_badge);
                if overlap_set.contains(&pkg) {
                    tags = tags.child(status_badge("Built in", BadgeTone::Warn, &t));
                }
                if let Some(vb) = verify_badge {
                    tags = tags.child(vb);
                }
                pkg_rows.push(
                    row(&t)
                        .child(checkbox_row(
                            format!("pkg-chk-{}", ix),
                            checked,
                            "",
                            &t,
                            cx.listener(move |this, _, _, cx| {
                                if this.packages.selected.contains(&pkg_chk) {
                                    this.packages.selected.remove(&pkg_chk);
                                } else {
                                    this.packages.selected.insert(pkg_chk.clone());
                                }
                                cx.notify();
                            }),
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(220.0))
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(tags)
                                .when_some(desc, |d, ds| {
                                    d.child(
                                        div()
                                            .w_full()
                                            .min_w(px(0.0))
                                            .text_size(px(12.0))
                                            .line_height(px(17.0))
                                            .text_color(t.fg_muted)
                                            .child(ds),
                                    )
                                }),
                        )
                        .child(
                            btn(
                                format!("pkg-rm-{}", ix),
                                "Remove",
                                BtnVariant::Flat,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let cfg = this.cfg.clone();
                                let p = pkg_rm.clone();
                                this.run_save(None, move || remove_packages(&cfg, &[p]), cx);
                            })),
                        ),
                );
            }
        }

        let count_label = if filter_txt.is_empty() {
            format!("{} declared", all_pkgs.len())
        } else {
            format!("{}/{} shown", vis_clone.len(), all_pkgs.len())
        };

        let search_row = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(220.0))
                    .child(self.packages.filter_input.clone()),
            )
            .child(
                btn("pkg-flt-clr", "Clear", BtnVariant::Flat, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.packages.filter_input.update(cx, |i, cx| i.clear(cx));
                        cx.notify();
                    }),
                ),
            );

        let bulk_actions = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .child(
                btn(
                    "pkg-sort",
                    if self.packages.sort_asc {
                        "Sort A → Z"
                    } else {
                        "Sort Z → A"
                    },
                    BtnVariant::Regular,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.packages.sort_asc = !this.packages.sort_asc;
                    cx.notify();
                })),
            )
            .child(btn_click(
                "pkg-sel-vis",
                if all_vis_selected {
                    "Unselect visible"
                } else {
                    "Select visible"
                },
                BtnVariant::Flat,
                vis_clone.is_empty(),
                &t,
                cx.listener(move |this, _, _, cx| {
                    if all_vis_selected {
                        for p in &vis_clone {
                            this.packages.selected.remove(p);
                        }
                    } else {
                        for p in &vis_clone {
                            this.packages.selected.insert(p.clone());
                        }
                    }
                    cx.notify();
                }),
            ))
            .child(btn_click(
                "pkg-rm-sel",
                format!("Remove selected ({})", sel_count),
                BtnVariant::Danger,
                sel_count == 0,
                &t,
                cx.listener(|this, _, _, cx| {
                    let mut list: Vec<String> = this.packages.selected.iter().cloned().collect();
                    list.sort();
                    let detail = list.join("\n");
                    let count = list.len();
                    this.open_confirm(
                        "Remove selected packages?",
                        format!("Remove {} selected package(s) from strata.extraPackages?", count),
                        Some(detail),
                        format!("Remove ({})", count),
                        true,
                        ConfirmAction::RemovePackages { packages: list },
                        cx,
                    );
                }),
            ))
            .when(!overlap_set.is_empty(), |d| {
                let red_list: Vec<String> = overlap_set.iter().cloned().collect();
                let cnt = red_list.len();
                d.child(
                    btn(
                        "pkg-prune-bi",
                        format!("Prune built-ins ({})", cnt),
                        BtnVariant::Regular,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let mut s = red_list.clone();
                        s.sort();
                        let det = s.join("\n");
                        this.open_confirm(
                            "Prune redundant built-in packages?",
                            format!(
                                "Remove {} package(s) already included by StrataOS core or desktop modules?",
                                cnt
                            ),
                            Some(det),
                            format!("Prune ({})", cnt),
                            false,
                            ConfirmAction::RemovePackages { packages: s },
                            cx,
                        );
                    })),
                )
            })
            .child(btn_click(
                "pkg-clr-all",
                "Clear all",
                BtnVariant::Flat,
                all_pkgs.is_empty(),
                &t,
                {
                    let all_for_clear = all_pkgs.clone();
                    cx.listener(move |this, _, _, cx| {
                    let mut dec = sorted_declared_packages(&all_for_clear, true);
                    dec.sort();
                    let count = dec.len();
                    this.open_confirm(
                        "Clear all extraPackages?",
                        format!(
                            "Remove all {} declared package(s) from strata.extraPackages in manifest.json?",
                            count
                        ),
                        Some(dec.join("\n")),
                        "Clear all",
                        true,
                        ConfirmAction::ClearAllPackages,
                        cx,
                    );
                    })
                },
            ));

        let mut body = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                section_title(
                    "Installed apps",
                    Some("Declared in your system configuration. Compare your selection with packages on this system."),
                    Some(
                        status_text("package", count_label, BadgeTone::Muted, &t)
                            .into_any_element(),
                    ),
                    &t,
                ),
            )
            .child(search_row)
            .child(bulk_actions);

        if !invalid_pkgs.is_empty() {
            let cnt = invalid_pkgs.len();
            let preview = invalid_pkgs
                .iter()
                .take(5)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            let invalid_for_btn = invalid_pkgs.clone();
            body = body.child(notice(
                BadgeTone::Err,
                format!(
                    "{} verification issue{} will block a rebuild",
                    cnt,
                    if cnt == 1 { "" } else { "s" }
                ),
                format!("Flagged attributes: {}", preview),
                Some(
                    btn(
                        "pkg-rm-inv",
                        format!("Remove invalid ({})", cnt),
                        BtnVariant::Danger,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let det = invalid_for_btn.join("\n");
                        this.open_confirm(
                            "Remove invalid packages?",
                            format!("Remove {} failing package attribute(s) from extraPackages?", cnt),
                            Some(det),
                            format!("Remove ({})", cnt),
                            true,
                            ConfirmAction::RemovePackages {
                                packages: invalid_for_btn.clone(),
                            },
                            cx,
                        );
                    }))
                    .into_any_element(),
                ),
                &t,
            ));
        }

        body = body.child(rows_card(&t, pkg_rows));

        // Pending removals.
        if !sync.pending_remove.is_empty() {
            let rm_all = sync.pending_remove.clone();
            let mut rm_rows: Vec<Div> = Vec::new();
            for (ix, pkg) in sync.pending_remove.iter().enumerate() {
                let pr = pkg.clone();
                rm_rows.push(
                    row(&t)
                        .child(icon("history", 16.0, t.warning))
                        .child(row_text(
                            pkg.clone(),
                            format!("Removed from manifest.json compared with {}", sync.baseline_label),
                            &t,
                        ))
                        .child(
                            btn(
                                format!("pkg-rest-{}", ix),
                                "Restore",
                                BtnVariant::Regular,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let cfg = this.cfg.clone();
                                let p = pr.clone();
                                this.run_save(None, move || add_packages(&cfg, &[p]), cx);
                            })),
                        ),
                );
            }
            body = body.child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(section_title(
                        "Removing on the next rebuild",
                        None,
                        Some(
                            btn(
                                "pkg-rest-all",
                                format!("Restore all ({})", rm_all.len()),
                                BtnVariant::Regular,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let cfg = this.cfg.clone();
                                let list = rm_all.clone();
                                this.run_save(None, move || add_packages(&cfg, &list), cx);
                            }))
                            .into_any_element(),
                        ),
                        &t,
                    ))
                    .child(rows_card(&t, rm_rows)),
            );
        }

        // Exact-name entry.
        let add_row = row(&t)
            .child(
                div()
                    .flex_1()
                    .min_w(px(220.0))
                    .child(self.packages.add_input.clone()),
            )
            .child(
                btn(
                    "pkg-add-btn",
                    "Add to configuration",
                    BtnVariant::Suggested,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.action_add_declared_packages(cx);
                })),
            );
        body = body.child(self.details(
            "add-by-name",
            "Add packages by exact name",
            card(&t).child(add_row).into_any_element(),
            cx,
        ));

        body.into_any_element()
    }

    fn render_packages_discover(
        &mut self,
        doc: crate::json::JsonValue,
        declared_set: &HashSet<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let nixpkgs_pill = self.packages.nixpkgs_pill.clone();

        let search_row = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(220.0))
                    .child(self.packages.nix_search_input.clone()),
            )
            .child(btn_click(
                "pkg-nix-search",
                if self.packages.search_loading {
                    "Searching…"
                } else {
                    "Search"
                },
                BtnVariant::Suggested,
                self.packages.search_loading,
                &t,
                cx.listener(|this, _, _, cx| {
                    this.trigger_async_package_search(cx);
                }),
            ))
            .child(
                btn("pkg-nix-clr", "Clear", BtnVariant::Flat, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.packages.nix_search_input.update(cx, |i, cx| i.clear(cx));
                        this.packages.search_seq = this.packages.search_seq.wrapping_add(1);
                        this.packages.search_loading = false;
                        this.packages.last_search_query.clear();
                        this.packages.last_search_hits.clear();
                        this.packages.last_search_error = None;
                        cx.notify();
                    }),
                ),
            );

        let mut body = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(search_row);

        if let Some(ref err) = self.packages.last_search_error {
            return body
                .child(notice(
                    BadgeTone::Warn,
                    "Nixpkgs search notice",
                    err.clone(),
                    None,
                    &t,
                ))
                .into_any_element();
        }

        if !self.packages.last_search_query.is_empty() {
            if self.packages.search_loading {
                return body
                    .child(rows_card(
                        &t,
                        vec![row(&t)
                            .child(icon("search", 16.0, t.accent))
                            .child(row_text(
                                "Searching nixpkgs…",
                                "Looking for packages matching your query.",
                                &t,
                            ))],
                    ))
                    .into_any_element();
            }
            body = body.child(
                div()
                    .px(px(4.0))
                    .text_size(px(12.0))
                    .text_color(t.fg_muted)
                    .child(format!(
                        "{} results for “{}”",
                        self.packages.last_search_hits.len(),
                        self.packages.last_search_query
                    )),
            );
            if self.packages.last_search_hits.is_empty() {
                body = body.child(rows_card(
                    &t,
                    vec![row(&t)
                        .child(icon("search", 16.0, t.fg_muted))
                        .child(row_text(
                            "No matching packages",
                            "Try a broader attribute or a scope prefix like kdePackages. or python3Packages.rich.",
                            &t,
                        ))],
                ));
            } else {
                let mut rows: Vec<Div> = Vec::new();
                for (ix, app) in self.packages.last_search_hits.iter().enumerate() {
                    let hit = &app.hit;
                    let attr_add = hit.attr.clone();
                    let attr_remove = hit.attr.clone();
                    let is_decl = declared_set.contains(&hit.attr);
                    let builtin = builtin_package_group(&doc, &hit.attr).is_some();
                    let detail = app.clone();
                    let icon_el = app.icon(38.0, &t);
                    let mut tags = div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(code_inline(hit.attr.clone(), &t));
                    if !hit.version.is_empty() {
                        tags = tags.child(status_badge(
                            format!("v{}", hit.version),
                            BadgeTone::Info,
                            &t,
                        ));
                    }
                    if hit.unfree {
                        tags = tags.child(status_badge("Unfree", BadgeTone::Info, &t));
                    }
                    if hit.broken {
                        tags = tags.child(status_badge("Broken", BadgeTone::Warn, &t));
                    }
                    if builtin {
                        tags = tags.child(status_badge("Built in", BadgeTone::Warn, &t));
                    }
                    if is_decl {
                        tags = tags.child(status_badge("Declared", BadgeTone::Ok, &t));
                    }
                    rows.push(
                        row(&t)
                            .child(
                                div()
                                    .id(("store-result", ix))
                                    .cursor_pointer()
                                    .flex_1()
                                    .min_w(px(220.0))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(11.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_store_app(detail.clone(), cx);
                                    }))
                                    .child(icon_el)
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
                                                    .text_color(t.fg)
                                                    .child(app.name.clone()),
                                            )
                                            .child(tags)
                                            .when(!app.summary.is_empty(), |d| {
                                                d.child(
                                                    div()
                                                        .w_full()
                                                        .min_w(px(0.0))
                                                        .text_size(px(12.0))
                                                        .line_height(px(17.0))
                                                        .text_color(t.fg_muted)
                                                        .child(app.summary.clone()),
                                                )
                                            }),
                                    ),
                            )
                            .child(if is_decl {
                                btn(
                                    format!("pks-tog-{}", ix),
                                    "Remove",
                                    BtnVariant::Regular,
                                    false,
                                    &t,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let cfg = this.cfg.clone();
                                    let a = attr_remove.clone();
                                    this.run_save(None, move || remove_packages(&cfg, &[a]), cx);
                                }))
                            } else {
                                btn(
                                    format!("pks-tog-{}", ix),
                                    "Add",
                                    BtnVariant::Suggested,
                                    false,
                                    &t,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let cfg = this.cfg.clone();
                                    let a = attr_add.clone();
                                    this.run_save(None, move || add_packages(&cfg, &[a]), cx);
                                }))
                            }),
                    );
                }
                body = body.child(rows_card(&t, rows));
            }
            return body.into_any_element();
        }

        // Featured / explore cards.
        let featured = FEATURED.details();
        let featured_card = div()
            .id(FEATURED.attr)
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(16.0))
            .p(px(18.0))
            .rounded(px(15.0))
            .bg(t.accent_softer)
            .border_1()
            .border_color(t.accent_border)
            .cursor_pointer()
            .hover(move |s| s.bg(t.accent_soft))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_store_app(featured.clone(), cx);
            }))
            .child(gpui::img(FEATURED.icon.clone()).size(px(64.0)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(220.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.accent)
                            .child("Featured · Audio editing"),
                    )
                    .child(
                        div()
                            .text_size(px(22.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.fg)
                            .child(FEATURED.name),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(18.0))
                            .text_color(t.fg_secondary)
                            .child("Record a podcast, trim a track, or mix your next song."),
                    ),
            )
            .child(icon("chevron-right", 18.0, t.fg_muted));

        let mut pick_cards: Vec<AnyElement> = Vec::new();
        for app in PICKS.iter() {
            let details = app.details();
            let icon_img = gpui::img(app.icon.clone()).size(px(44.0));
            let card_el = div()
                .id(app.attr)
                .flex_1()
                .min_w(px(260.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(11.0))
                .p(px(12.0))
                .rounded(px(12.0))
                .bg(t.card_bg)
                .border_1()
                .border_color(t.border)
                .shadow_xs()
                .cursor_pointer()
                .hover(move |s| s.bg(t.hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_store_app(details.clone(), cx);
                }))
                .child(icon_img)
                .child(row_text(app.name, app.category, &t))
                .child(icon("chevron-right", 15.0, t.fg_muted));
            pick_cards.push(card_el.into_any_element());
        }

        let featured_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(featured_card)
            .child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(section_title(
                        "Explore apps",
                        None,
                        Some(status_text("package", nixpkgs_pill, BadgeTone::Muted, &t).into_any_element()),
                        &t,
                    ))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_start()
                            .gap(px(10.0))
                            .children(pick_cards),
                    ),
            );

        body.child(featured_section).into_any_element()
    }

    fn render_packages_sources(
        &self,
        doc: crate::json::JsonValue,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let is_origin = doc
            .get("edition")
            .and_then(|v| v.as_str())
            .unwrap_or("origin")
            == "origin";
        let feat = |name: &str, default: bool| {
            doc.get_path(&["features", name])
                .and_then(|v| v.as_bool())
                .unwrap_or(default)
        };
        let flatpak_on = feat("flatpak", !is_origin);
        let containers_on = feat("containers", false);
        let nix_ld_on = feat("nixLd", false);

        let toggle_btn = |id: &'static str, feature: &'static str, enabled: bool, cx: &mut Context<Self>| {
            let cfg = self.cfg.clone();
            let next = !enabled;
            btn_click(
                id,
                if enabled { "Disable" } else { "Enable" },
                if enabled {
                    BtnVariant::Flat
                } else {
                    BtnVariant::Suggested
                },
                false,
                &t,
                cx.listener(move |this, _, _, cx| {
                    let cfg = cfg.clone();
                    this.run_save(None, move || set_feature(&cfg, feature, next), cx);
                }),
            )
        };

        let source_rows = vec![
            row(&t)
                .child(icon("package", 18.0, t.accent))
                .child(row_text(
                    "Flatpak (Flathub)",
                    "Sandboxed, up-to-date GUI apps without rebuilding NixOS. Flathub is registered automatically after rebuild.",
                    &t,
                ))
                .child(status_badge(
                    if flatpak_on { "ENABLED" } else { "OFF" },
                    if flatpak_on {
                        BadgeTone::Ok
                    } else {
                        BadgeTone::Muted
                    },
                    &t,
                ))
                .child(toggle_btn("src-toggle-flatpak", "flatpak", flatpak_on, cx)),
            row(&t)
                .child(icon("terminal", 18.0, t.accent))
                .child(row_text(
                    "Distrobox (Arch Linux · pacman & AUR)",
                    "Run Arch inside Podman with yay/paru and export apps to your desktop menu via distrobox-export.",
                    &t,
                ))
                .child(status_badge(
                    if containers_on { "ENABLED" } else { "OFF" },
                    if containers_on {
                        BadgeTone::Ok
                    } else {
                        BadgeTone::Muted
                    },
                    &t,
                ))
                .child(toggle_btn(
                    "src-toggle-containers",
                    "containers",
                    containers_on,
                    cx,
                )),
            row(&t)
                .child(icon("apps", 18.0, t.accent))
                .child(row_text(
                    "AppImage (GitHub Releases)",
                    "Run downloaded .AppImage apps directly on desktop via programs.appimage + binfmt.",
                    &t,
                ))
                .child(status_badge("BUILT IN", BadgeTone::Ok, &t)),
            row(&t)
                .child(icon("settings", 18.0, t.accent))
                .child(row_text(
                    "Generic Linux Binaries (nix-ld)",
                    "Allows running unpatched prebuilt Linux CLI binaries and tarballs.",
                    &t,
                ))
                .child(status_badge(
                    if nix_ld_on { "ENABLED" } else { "OFF" },
                    if nix_ld_on {
                        BadgeTone::Ok
                    } else {
                        BadgeTone::Muted
                    },
                    &t,
                ))
                .child(toggle_btn("src-toggle-nixld", "nixLd", nix_ld_on, cx)),
        ];

        let preset = doc
            .get_path(&["persistence", "preset"])
            .and_then(|v| v.as_str())
            .unwrap_or(if is_origin { "minimal" } else { "workstation" });
        let flatpak_cmd = if preset == "minimal" {
            "flatpak install --user flathub <app-id>"
        } else {
            "flatpak install flathub <app-id>"
        };
        let flatpak_hint = if preset == "minimal" {
            "Uses --user so apps persist on Origin's minimal layout"
        } else {
            "After enabling Flatpak & rebuilding"
        };

        let copy_row = |id: &'static str,
                        title: &'static str,
                        hint: &'static str,
                        cmd: &'static str,
                        cx: &mut Context<Self>| {
            row(&t)
                .child(row_text(title, hint, &t))
                .child(code_inline(cmd, &t))
                .child(btn_click(
                    id,
                    "Copy",
                    BtnVariant::Flat,
                    false,
                    &t,
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(cmd.to_string()));
                        this.set_status(true, format!("Copied: {cmd}"), cx);
                    }),
                ))
        };

        let user_scope = preset == "minimal";
        let fp_input = self.packages.flatpak_input.clone();
        let fp_dry_run = self.cfg.dry_run.value;
        let flatpak_install_row = row(&t)
            .child(div().flex_1().min_w(px(220.0)).child(fp_input.clone()))
            .child(btn_click(
                "src-flatpak-install",
                "Install from Flathub",
                BtnVariant::Suggested,
                self.worker_busy || !flatpak_on,
                &t,
                cx.listener(move |this, _, _, cx| {
                    let app_id = fp_input.read(cx).text().trim().to_string();
                    this.run_with_progress(
                        "Installing from Flathub",
                        move |on_progress| {
                            install_flatpak_app(&app_id, user_scope, fp_dry_run, on_progress)
                        },
                        cx,
                    );
                }),
            ));

        let quick_cmds = rows_card(
            &t,
            vec![
                flatpak_install_row,
                copy_row("src-copy-flatpak", "Install from Flathub (CLI)", flatpak_hint, flatpak_cmd, cx),
                copy_row(
                    "src-copy-arch",
                    "Create Arch + AUR container",
                    "After enabling Distrobox & rebuilding",
                    "distrobox create --name arch --image archlinux:latest",
                    cx,
                ),
                copy_row(
                    "src-copy-export",
                    "Export Arch app to desktop menu",
                    "Inside the Arch container",
                    "distrobox-export --app <name>",
                    cx,
                ),
                row(&t)
                    .child(row_text(
                        "Update Nix package versions",
                        "Refresh nixpkgs (nixos-unstable) lockfile in one click",
                        &t,
                    ))
                    .child(btn_click(
                        "src-update-flake",
                        "Update Nix",
                        BtnVariant::Suggested,
                        self.worker_busy,
                        &t,
                        cx.listener(|this, _, _, cx| {
                            let cfg = this.cfg.clone();
                            this.run_with_progress(
                                "Updating Nix packages",
                                move |on_progress| update_flake_inputs(&cfg, on_progress),
                                cx,
                            );
                        }),
                    )),
            ],
        );

        let review_btn = btn_click(
            "src-review-apply",
            "Review & Apply",
            BtnVariant::Suggested,
            false,
            &t,
            cx.listener(|this, _, _, cx| {
                this.switch_to_page("lifecycle", cx);
            }),
        )
        .into_any_element();

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(notice(
                BadgeTone::Info,
                "Install software from multiple sources",
                "Toggle Flatpak, Distrobox (Arch/AUR), or nix-ld below, then review and apply your changes.",
                Some(review_btn),
                &t,
            ))
            .child(rows_card(&t, source_rows))
            .child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(section_title("Quick commands", None, None, &t))
                    .child(quick_cmds),
            )
            .into_any_element()
    }

    fn render_packages_devenv(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let projects = self.packages.devenv_projects.as_deref().unwrap_or(&[]);

        let refresh_btn = btn_click(
            "devenv-refresh",
            "Rescan",
            BtnVariant::Flat,
            false,
            &t,
            cx.listener(|this, _, _, cx| {
                this.packages.devenv_projects = Some(
                    default_projects_dir()
                        .map(|d| scan_projects_dir(&d))
                        .unwrap_or_default(),
                );
                cx.notify();
            }),
        )
        .into_any_element();

        let content = if projects.is_empty() {
            rows_card(
                &t,
                vec![row(&t)
                    .child(icon("terminal", 16.0, t.fg_muted))
                    .child(row_text(
                        "No projects found in ~/Projects",
                        "Create a project folder under ~/Projects and click Rescan to detect its stack.",
                        &t,
                    ))],
            )
        } else {
            let mut rows_out = Vec::with_capacity(projects.len());
            for (idx, proj) in projects.iter().enumerate() {
                let labels = proj.detected.labels();
                let subtitle = if labels.is_empty() {
                    "No language markers detected".to_string()
                } else {
                    format!("Detected: {}", labels.join(", "))
                };
                let proj_path = proj.path.clone();
                let proj_stack = proj.detected;
                let proj_name = proj.name.clone();
                let action = if proj.has_devenv {
                    status_badge("READY", BadgeTone::Ok, &t).into_any_element()
                } else {
                    btn_click(
                        format!("devenv-create-{idx}"),
                        "Create devenv.nix",
                        BtnVariant::Suggested,
                        false,
                        &t,
                        cx.listener(move |this, _, _, cx| {
                            match write_devenv_files(&proj_path, &proj_stack, false) {
                                Ok(msg) => {
                                    this.packages.devenv_projects = Some(
                                        default_projects_dir()
                                            .map(|d| scan_projects_dir(&d))
                                            .unwrap_or_default(),
                                    );
                                    this.set_status(true, msg, cx);
                                }
                                Err(err) => {
                                    this.set_status(
                                        false,
                                        format!("Could not set up {proj_name}: {err}"),
                                        cx,
                                    );
                                }
                            }
                        }),
                    )
                    .into_any_element()
                };

                rows_out.push(
                    row(&t)
                        .child(icon("terminal", 16.0, t.accent))
                        .child(row_text(proj.name.clone(), subtitle, &t))
                        .child(action),
                );
            }
            rows_card(&t, rows_out)
        };

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(notice(
                BadgeTone::Info,
                "Per-project dev environments (devenv)",
                "Scans ~/Projects for Cargo.toml, pyproject.toml, package.json, go.mod, and CMakeLists.txt, and creates devenv.nix + .envrc without touching existing files.",
                Some(refresh_btn),
                &t,
            ))
            .child(content)
            .into_any_element()
    }
}
