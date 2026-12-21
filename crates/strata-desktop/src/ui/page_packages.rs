//! Apps (`packages`): installed declarations and software discovery.

use super::design_system::{
    btn, btn_click, card, checkbox_row, code_inline, icon, notice, row, row_text, rows_card,
    section_title, segment, segmented_bar, status_badge, status_text, BadgeTone, BtnVariant,
};
use super::software::{FEATURED, PICKS};
use super::state::{ConfirmAction, PathTarget};
use super::StrataApp;
use crate::devenv::{scan_workspace, DirenvAllowPlan, DirenvState, ProjectPlan, Setup};
use crate::lifecycle::check_flake_inputs;
use crate::packages::{
    compute_package_sync_for_config, is_valid_flatpak_id, PackageSyncReport, PackageSyncState,
    PackageVerifyInfo, VerifyStatus,
};
use crate::state::{list_packages, parse_package_input, remove_packages};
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
        self.packages.inventory = crate::packages::profile_inventory(&self.cfg, &doc);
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
        self.preview_packages(items, false, cx);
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
                self.packages.inventory.contains_key(&app.hit.attr),
                declared_set
                    .contains(&app.hit.attr)
                    .then(|| sync.state_for(&app.hit.attr)),
                cx,
            );
        }
        let overlap_set: HashSet<String> = all_pkgs
            .iter()
            .filter(|p| self.packages.inventory.contains_key(*p))
            .cloned()
            .collect();

        let tab_bar = segmented_bar(&t)
            .child(
                segment(
                    "pkg-tab-installed",
                    format!("Saved · {}", all_pkgs.len()),
                    self.packages.tab == 0,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.packages.tab = 0;
                    cx.notify();
                })),
            )
            .child(
                segment("pkg-tab-discover", "Discover", self.packages.tab == 1, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.packages.tab = 1;
                        cx.notify();
                    }),
                ),
            )
            .child(
                segment("pkg-tab-sources", "Sources", self.packages.tab == 2, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.packages.tab = 2;
                        this.load_tack(cx);
                    }),
                ),
            )
            .child(
                segment("pkg-tab-devenv", "Dev Envs", self.packages.tab == 3, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.packages.tab = 3;
                        if !this.packages.devenv_loading {
                            this.trigger_async_devenv_scan(cx);
                        } else {
                            cx.notify();
                        }
                    }),
                ),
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
                btn("pkg-import", "Import…", BtnVariant::Flat, false, &t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.prompt_open_path(
                            "Import Package List (.txt, JSON Array, or manifest.json)",
                            PathTarget::ImportPackages,
                            cx,
                        );
                    },
                )),
            )
            .child(
                btn("pkg-export", "Export…", BtnVariant::Flat, false, &t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.prompt_save_path(
                            "Export Declared Packages (.txt or .json)",
                            "strata-packages.txt",
                            PathTarget::ExportPackages,
                            cx,
                        );
                    },
                )),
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
            .when(self.packages.tab != 3, |d| d.child(toolbar))
            .when(self.packages.tab == 3, |d| {
                d.child(
                    div()
                        .w(px(250.))
                        .flex()
                        .flex_col()
                        .child(self.packages.devenv_filter.clone()),
                )
                    .child(btn_click(
                        "devenv-refresh",
                        "Rescan",
                        BtnVariant::Flat,
                        self.packages.devenv_loading,
                        &t,
                        cx.listener(|this, _, _, cx| this.trigger_async_devenv_scan(cx)),
                    ))
            });

        let body = if self.packages.tab == 0 {
            self.render_packages_installed(all_pkgs, doc, sync, overlap_set, cx)
        } else if self.packages.tab == 1 {
            self.render_packages_discover(&declared_set, cx)
        } else if self.packages.tab == 2 {
            self.render_packages_sources(doc, cx)
        } else {
            self.render_packages_devenv(&doc, cx)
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
                        if all_pkgs.is_empty() {
                            "apps"
                        } else {
                            "search"
                        },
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
                    PackageSyncState::DeclaredOnly => status_badge("Declared", BadgeTone::Info, &t),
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
                if let Some(reason) = self.packages.inventory.get(&pkg) {
                    tags = tags.child(status_badge(reason.clone(), BadgeTone::Warn, &t));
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
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let cfg = this.cfg.clone();
                                    let p = pkg_rm.clone();
                                    this.run_save(None, move || remove_packages(&cfg, &[p]), cx);
                                },
                            )),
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
                btn("pkg-flt-clr", "Clear", BtnVariant::Flat, false, &t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.packages.filter_input.update(cx, |i, cx| i.clear(cx));
                        cx.notify();
                    },
                )),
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
                    "Installed apps and saved changes",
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
                            format!(
                                "Remove {} failing package attribute(s) from extraPackages?",
                                cnt
                            ),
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
                            format!(
                                "Removed from manifest.json compared with {}",
                                sync.baseline_label
                            ),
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
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.preview_packages(vec![pr.clone()], false, cx);
                                },
                            )),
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
                                this.preview_packages(rm_all.clone(), false, cx);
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
                    .flex()
                    .flex_col()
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
            .child(if self
                .packages
                .nix_search_input
                .read(cx)
                .text()
                .trim()
                .is_empty()
            {
                btn("pkg-nix-clr", "Clear", BtnVariant::Flat, true, &t).into_any_element()
            } else {
                btn("pkg-nix-clr", "Clear", BtnVariant::Flat, false, &t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.packages
                            .nix_search_input
                            .update(cx, |i, cx| i.clear(cx));
                        this.packages.search_seq = this.packages.search_seq.wrapping_add(1);
                        this.packages.search_loading = false;
                        this.packages.last_search_query.clear();
                        this.packages.last_search_hits.clear();
                        this.packages.last_search_error = None;
                        cx.notify();
                    }))
                    .into_any_element()
            });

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
                    let builtin = self.packages.inventory.get(&hit.attr);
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
                    if let Some(reason) = builtin {
                        tags = tags.child(status_badge(reason.clone(), BadgeTone::Warn, &t));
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
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        let cfg = this.cfg.clone();
                                        let a = attr_remove.clone();
                                        this.run_save(
                                            None,
                                            move || remove_packages(&cfg, &[a]),
                                            cx,
                                        );
                                    },
                                ))
                            } else {
                                btn(
                                    format!("pks-tog-{}", ix),
                                    "Add",
                                    BtnVariant::Suggested,
                                    builtin.is_some(),
                                    &t,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.preview_packages(vec![attr_add.clone()], false, cx);
                                    },
                                ))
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
                        Some(
                            status_text("package", nixpkgs_pill, BadgeTone::Muted, &t)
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
        let flatpak_on = doc
            .get_path(&["features", "flatpak"])
            .and_then(|v| v.as_bool())
            .unwrap_or(!is_origin);
        let containers_on = doc
            .get_path(&["features", "containers"])
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let flatpak_decision = crate::packages::flatpak_install_scope(&self.cfg, &doc);
        let scope_note = match &flatpak_decision {
            Ok(scope) if scope.is_user() => {
                "Installs per-user so apps persist on the active minimal layout.".to_string()
            }
            Ok(_) => "Install sandboxed GUI apps for all users without rebuilding.".to_string(),
            Err(e) => e.clone(),
        };
        let flatpak_blocked = flatpak_decision.is_err();
        let doc_for_click = doc.clone();

        let fp_input = self.packages.flatpak_input.clone();

        let flathub_card = rows_card(
            &t,
            vec![if flatpak_on {
                row(&t)
                    .child(
                div()
                    .flex_1()
                    .min_w(px(220.0))
                    .flex()
                    .flex_col()
                    .child(fp_input.clone()),
            )
                    .child(btn_click(
                        "src-flatpak-install",
                        "Install",
                        BtnVariant::Suggested,
                        self.worker_busy || flatpak_blocked,
                        &t,
                        cx.listener(move |this, _, _, cx| {
                            let app_id = fp_input.read(cx).text().trim().to_string();
                            if !is_valid_flatpak_id(&app_id) {
                                this.set_status(false, "Enter a reverse-DNS app ID", cx);
                                return;
                            }
                            match crate::packages::flatpak_install_scope(
                                &this.cfg,
                                &doc_for_click,
                            ) {
                                Ok(scope) => {
                                    let user_scope = scope.is_user();
                                    let label = scope.label();
                                    this.review_software(
                                        format!("Install {app_id} immediately for {label}."),
                                        "Register Flathub if missing. The Nix manifest stays unchanged.",
                                        "Install",
                                        ConfirmAction::Flatpak(
                                            app_id,
                                            user_scope,
                                            Box::new(doc_for_click.clone()),
                                        ),
                                        cx,
                                    );
                                }
                                Err(e) => this.set_status(false, e, cx),
                            }
                        }),
                    ))
            } else {
                row(&t)
                    .child(icon("package", 16.0, t.fg_muted))
                    .child(row_text(
                        "Flatpak is off",
                        "Enable it in Usage & features to install Flathub apps here.",
                        &t,
                    ))
                    .child(btn_click(
                        "src-open-features",
                        "Open Usage & features",
                        BtnVariant::Flat,
                        false,
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.switch_to_page("profiles", cx);
                        }),
                    ))
            }],
        );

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

        let mut sections = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(section_title(
                        "Flathub",
                        Some(scope_note.as_str()),
                        None,
                        &t,
                    ))
                    .child(flathub_card),
            );

        if containers_on {
            sections = sections.child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(section_title("Arch / AUR (Distrobox)", None, None, &t))
                    .child(rows_card(
                        &t,
                        vec![
                            copy_row(
                                "src-copy-arch",
                                "Create Arch container",
                                "Run once in a terminal",
                                "distrobox create --name arch --image archlinux:latest",
                                cx,
                            ),
                            copy_row(
                                "src-copy-export",
                                "Export GUI app",
                                "Run inside the Arch container",
                                "distrobox-export --app <name>",
                                cx,
                            ),
                        ],
                    )),
            );
        }

        sections.child(self.tack_browser(&doc, cx)).into_any_element()
    }

    pub(super) fn trigger_async_devenv_scan(&mut self, cx: &mut Context<Self>) {
        self.packages.devenv_scan_seq = self.packages.devenv_scan_seq.wrapping_add(1);
        let seq = self.packages.devenv_scan_seq;
        self.packages.devenv_loading = true;
        cx.notify();
        self.run_bg(
            scan_workspace,
            move |this, scan, cx| {
                if this.packages.devenv_scan_seq != seq {
                    return;
                }
                this.packages.devenv_loading = false;
                this.packages.devenv_scan = scan;
                cx.notify();
            },
            cx,
        );
    }

    fn enable_project_tools(&mut self, cx: &mut Context<Self>) {
        if self.packages.saving_project_tools || self.worker_busy {
            return;
        }
        self.packages.saving_project_tools = true;
        cx.notify();
        let cfg = self.cfg.clone();
        self.run_bg(
            move || crate::state::set_feature(&cfg, "projectTools", true),
            |this, result, cx| {
                this.packages.saving_project_tools = false;
                let saved = result.as_ref().is_ok_and(|out| !out.dry_run);
                this.finish_save(None, result, cx);
                if saved && this.active_page == "packages" && this.packages.tab == 3 {
                    this.switch_to_page("lifecycle", cx);
                    this.set_status(
                        true,
                        "Developer tools saved. Review the rebuild to install them.",
                        cx,
                    );
                }
            },
            cx,
        );
    }

    fn render_packages_devenv(
        &self,
        doc: &crate::json::JsonValue,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let scan = &self.packages.devenv_scan;
        let projects = &scan.projects;
        let query = self
            .packages
            .devenv_filter
            .read(cx)
            .text()
            .trim()
            .to_lowercase();
        let loading = self.packages.devenv_loading;
        let enabled = doc
            .get_path(&["features", "projectTools"])
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let desktop = doc
            .get_path(&["desktop", "enable"])
            .and_then(|v| v.as_bool())
            .unwrap_or_else(|| doc.get("profile").and_then(|v| v.as_str()) != Some("server"));

        let content = if projects.is_empty() && loading {
            rows_card(
                &t,
                vec![row(&t)
                    .child(icon("terminal", 16.0, t.fg_muted))
                    .child(row_text(
                        "Scanning projects…",
                        "Looking for language markers under ~/Projects.",
                        &t,
                    ))],
            )
        } else if projects.is_empty() {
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
            for (idx, (proj, setup, direnv_state)) in projects.iter().enumerate() {
                let labels = proj.detected.labels();
                if !query.is_empty()
                    && !proj.name.to_lowercase().contains(&query)
                    && !labels
                        .iter()
                        .any(|label| label.to_lowercase().contains(&query))
                {
                    continue;
                }
                let mut subtitle = if labels.is_empty() {
                    "No language markers detected".to_string()
                } else {
                    format!("Detected: {}", labels.join(", "))
                };
                let proj_path = proj.path.clone();
                let proj_stack = proj.detected;
                let allow_only = matches!(setup, Setup::Existing)
                    && *direnv_state == DirenvState::Blocked;
                let button = match setup {
                    Setup::New => Some("Review setup"),
                    Setup::KeepEnvrc => {
                        subtitle.push_str(" · Keep existing .envrc");
                        Some("Review devenv.nix")
                    }
                    Setup::Recover => Some("Review recovery"),
                    Setup::Existing => match direnv_state {
                        DirenvState::Allowed => {
                            subtitle.push_str(" · Active (direnv allowed)");
                            None
                        }
                        DirenvState::Blocked => {
                            subtitle.push_str(" · direnv blocked");
                            Some("Allow direnv")
                        }
                        DirenvState::Unavailable => {
                            subtitle.push_str(" · devenv.nix and .envrc present");
                            None
                        }
                    },
                    Setup::Manual => {
                        subtitle.push_str(
                            " · Existing devenv.nix · Review manually before using devenv shell",
                        );
                        None
                    }
                    Setup::Blocked => {
                        subtitle
                            .push_str(" · Check permissions or links for devenv.nix and .envrc");
                        None
                    }
                };
                let action = if allow_only {
                    let scan_seq = self.packages.devenv_scan_seq;
                    btn_click(
                        format!("devenv-allow-{idx}"),
                        "Allow direnv",
                        BtnVariant::Suggested,
                        loading,
                        &t,
                        cx.listener(move |this, _, _, cx| {
                            let path = proj_path.clone();
                            this.run_bg(
                                move || DirenvAllowPlan::inspect(&path),
                                move |this, res, cx| {
                                    if this.packages.devenv_scan_seq != scan_seq
                                        || this.packages.tab != 3
                                        || this.active_page != "packages"
                                        || this.active_modal.is_some()
                                    {
                                        return;
                                    }
                                    match res {
                                        Ok(plan) => this.open_confirm(
                                            "Allow direnv for this project",
                                            "Review .envrc before approving. direnv will run it automatically whenever you enter this directory.",
                                            Some(plan.preview()),
                                            if this.cfg.dry_run.value { "Simulate" } else { "Allow direnv" },
                                            false,
                                            ConfirmAction::AllowDirenv(plan),
                                            cx,
                                        ),
                                        Err(e) => this.set_status(false, e, cx),
                                    }
                                },
                                cx,
                            );
                        }),
                    )
                    .into_any_element()
                } else if let Some(label) = button {
                    let scan_seq = self.packages.devenv_scan_seq;
                    btn_click(
                        format!("devenv-create-{idx}"),
                        label,
                        BtnVariant::Suggested,
                        loading,
                        &t,
                        cx.listener(move |this, _, _, cx| {
                            let path = proj_path.clone();
                            this.run_bg(
                                move || {
                                    if crate::devenv::detect_stack(&path) != proj_stack {
                                        return Err(
                                            "Project changed. Rescan before setup.".to_string()
                                        );
                                    }
                                    ProjectPlan::inspect(&path, proj_stack)
                                },
                                move |this, res, cx| {
                                    if this.packages.devenv_scan_seq != scan_seq
                                        || this.packages.tab != 3
                                        || this.active_page != "packages"
                                        || this.active_modal.is_some()
                                    {
                                        return;
                                    }
                                    match res {
                                        Ok(plan) => {
                                            let msg = if plan.keeps_envrc() {
                                                "Only this project changes. Your existing .envrc is kept until you approve it."
                                            } else {
                                                "Only this project changes. New .envrc files are allowed in direnv automatically."
                                            };
                                            this.open_confirm(
                                                "Review project files",
                                                msg,
                                                Some(plan.preview()),
                                                if this.cfg.dry_run.value { "Simulate" } else { "Create files" },
                                                false,
                                                ConfirmAction::Project(plan),
                                                cx,
                                            );
                                        }
                                        Err(e) => this.set_status(false, e, cx),
                                    }
                                },
                                cx,
                            );
                        }),
                    )
                    .into_any_element()
                } else {
                    btn_click(
                        format!("devenv-path-{idx}"),
                        "Copy path",
                        BtnVariant::Flat,
                        false,
                        &t,
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                proj_path.display().to_string(),
                            ));
                            this.set_status(true, "Copied project path", cx);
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
            if rows_out.is_empty() {
                rows_out.push(row(&t).child("No matching projects"));
            }
            rows_card(&t, rows_out)
        };

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .when(loading || scan.missing.is_empty(), |d| d.child(notice(
                BadgeTone::Info,
                "Project environments · ~/Projects",
                "Preview devenv.nix and .envrc before creating files. New .envrc files are allowed automatically; approve existing projects below.",
                None,
                &t,
            )))
            .when(!loading && !scan.missing.is_empty(), |d| {
                let (title, body, label) = if !desktop {
                    ("Developer tools need a desktop profile", "Choose a desktop profile to use project environments.", "View profiles")
                } else if enabled {
                    ("Developer tools saved", "Review the rebuild to install devenv and direnv. After activation, open a new terminal.", "Review rebuild")
                } else {
                    ("Set up developer tools", "Install devenv and direnv with shell integration. Review the rebuild before applying, then approve projects here.", "Enable developer tools")
                };
                let action = btn_click(
                    "devenv-enable",
                    if self.packages.saving_project_tools { "Saving…" } else { label },
                    BtnVariant::Suggested,
                    self.worker_busy || self.packages.saving_project_tools,
                    &t,
                    cx.listener(move |this, _, _, cx| {
                        if !desktop {
                            this.switch_to_page("profiles", cx);
                        } else if enabled {
                            this.switch_to_page("lifecycle", cx);
                        } else {
                            this.enable_project_tools(cx);
                        }
                    }),
                );
                d.child(notice(
                    BadgeTone::Info,
                    format!("{title} · Missing: {}", scan.missing.join(", ")),
                    body,
                    Some(action.into_any_element()),
                    &t,
                ))
            })
            .child(content)
            .into_any_element()
    }
}
