//! Declarative Packages (`packages`).

use super::design_system::{
    badge, btn, btn_click, callout, checkbox, code_pill, empty_state, list_row, page_header, panel,
    section_header, BadgeTone, BtnVariant,
};
use super::state::{ConfirmAction, PathTarget};
use super::software::{Featured, FEATURED, PICKS};
use super::StrataApp;
use crate::lifecycle::check_flake_inputs;
use crate::packages::{
    builtin_package_group, compute_package_sync_for_config, redundant_builtin_packages,
    PackageSyncState, PackageVerifyInfo, VerifyStatus,
};
use crate::state::{add_packages, list_packages, parse_package_input, remove_packages};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};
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
        let nixpkgs_pill = self.packages.nixpkgs_pill.clone();

        let hdr_actions = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .child(btn_click(
                "pkg-verify",
                if self.packages.verify_loading {
                    "Verifying..."
                } else {
                    "Verify names"
                },
                BtnVariant::Tonal,
                self.packages.verify_loading,
                &t,
                cx.listener(|this, _, _, cx| {
                    this.trigger_async_package_verify(cx);
                }),
            ))
            .child(
                btn("pkg-import", "Import...", BtnVariant::Secondary, false, &t).on_click(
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
                btn("pkg-export", "Export...", BtnVariant::Secondary, false, &t).on_click(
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
                        "Rebuild & Switch →",
                        BtnVariant::Primary,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.switch_to_page("lifecycle", cx);
                    })),
                )
            })
            .into_any_element();

        // Search and declarations
        let manual_entry = panel(&t)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w(px(220.0)).child(self.packages.add_input.clone()))
                    .child(
                        btn("pkg-add-btn", "Add to configuration", BtnVariant::Primary, false, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.action_add_declared_packages(cx);
                            })),
                    ),
            );

        let mut discover_panel = panel(&t)
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w(px(220.0)).child(self.packages.nix_search_input.clone()))
                    .child(btn_click(
                        "pkg-nix-search",
                        if self.packages.search_loading { "Searching..." } else { "Search" },
                        BtnVariant::Primary,
                        self.packages.search_loading,
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.trigger_async_package_search(cx);
                        }),
                    ))
                    .child(
                        btn("pkg-nix-clr", "Clear", BtnVariant::Secondary, false, &t).on_click(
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
                    ),
            );

        if let Some(ref err) = self.packages.last_search_error {
            discover_panel = discover_panel.child(callout(
                BadgeTone::Warn,
                "Nixpkgs Search Notice",
                err.clone(),
                None,
                &t,
            ));
        } else if !self.packages.last_search_query.is_empty() && !self.packages.search_loading {
            discover_panel = discover_panel
                .child(div().text_size(px(11.5)).text_color(t.fg_muted).child(format!(
                    "{} results for “{}”",
                    self.packages.last_search_hits.len(),
                    self.packages.last_search_query
                )))
                .when(self.packages.last_search_hits.is_empty(), |d| {
                    d.child(empty_state(
                        "No matching packages",
                        "Try a broader attribute or explicit scope prefix like `kdePackages.` or `python3Packages.rich`.",
                        &t,
                    ))
                })
                .when(!self.packages.last_search_hits.is_empty(), |d| {
                    d.child(
                        div()
                            .id("pkg-search-scroll")
                            .w_full()
                            .min_w_0()
                            .max_h(px(260.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .children(self.packages.last_search_hits.iter().enumerate().map(|(ix, app)| {
                                let hit = &app.hit;
                                let attr_add = hit.attr.clone();
                                let is_decl = declared_set.contains(&hit.attr);
                                let detail = app.clone();
                                list_row(&t)
                                    .child(
                                        div()
                                            .id(("store-result", ix))
                                            .cursor_pointer()
                                            .flex_1()
                                            .min_w(px(220.0))
                                            .flex()
                                            .gap(px(12.0))
                                            .items_center()
                                            .rounded(px(10.0))
                                            .hover(|style| style.bg(t.hover_wash))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_store_app(detail.clone(), cx);
                                            }))
                                            .child(app.icon(48., &t))
                                            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(3.0))
                                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(app.name.clone()))
                                            .child(
                                                div()
                                                    .w_full()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_row()
                                                    .flex_wrap()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .child(code_pill(hit.attr.clone(), &t))
                                                    .when(!hit.version.is_empty(), |d| {
                                                        d.child(badge(format!("v{}", hit.version), BadgeTone::Info, &t))
                                                    })
                                                    .when(hit.unfree, |d| {
                                                        d.child(badge("UNFREE", BadgeTone::Info, &t))
                                                    })
                                                    .when(hit.broken, |d| {
                                                        d.child(badge("BROKEN", BadgeTone::Warn, &t))
                                                    })
                                                    .when(builtin_package_group(&doc, &hit.attr).is_some(), |d| {
                                                        d.child(badge("BUILT-IN", BadgeTone::Warn, &t))
                                                    })
                                                    .when(is_decl, |d| {
                                                        d.child(badge("DECLARED", BadgeTone::Ok, &t))
                                                    }),
                                            )
                                            .when(!app.summary.is_empty(), |d| {
                                                d.child(div().w_full().min_w_0().text_size(px(11.5)).text_color(t.fg_muted).child(app.summary.clone()))
                                            }))
                                            .child(div().text_color(t.primary).child("›")),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .flex()
                                            .flex_row()
                                            .flex_wrap()
                                            .gap(px(6.0))
                                            .child(
                                                btn(
                                                    format!("pks-tog-{}", ix),
                                                    if is_decl { "Remove" } else { "+ Add" },
                                                    if is_decl { BtnVariant::Secondary } else { BtnVariant::Tonal },
                                                    false,
                                                    &t,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let cfg = this.cfg.clone();
                                                    let a = attr_add.clone();
                                                    if is_decl {
                                                        this.run_save(None, move || remove_packages(&cfg, &[a]), cx);
                                                    } else {
                                                        this.run_save(None, move || add_packages(&cfg, &[a]), cx);
                                                    }
                                                })),
                                            ),
                                    )
                            })),
                    )
                });
        }

        if self.packages.last_search_query.is_empty() && !self.packages.search_loading {
            let card = |app: &'static Featured| {
                div()
                    .id(app.attr)
                    .cursor_pointer()
                    .hover(|style| style.bg(t.hover_wash))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_store_app(app.details(), cx);
                    }))
            };
            let waveform = div().flex().items_center().gap(px(4.0)).children(
                [12., 24., 44., 28., 60., 86., 56., 36., 18., 32., 66., 48., 24., 14.]
                    .into_iter()
                    .map(|height| {
                        div()
                            .w(px(6.0))
                            .h(px(height))
                            .rounded_full()
                            .bg(if height > 40.0 { t.primary } else { t.ok_fg })
                    }),
            );
            let featured = card(&FEATURED)
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(16.0))
                .rounded(px(16.0))
                .p(px(20.0))
                .bg(t.primary_soft)
                .child(gpui::img(FEATURED.icon.clone()).size(px(72.0)))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(210.0))
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(super::design_system::eyebrow("FEATURED  /  AUDIO", &t))
                        .child(div().text_size(px(26.0)).font_weight(gpui::FontWeight::BOLD).child(FEATURED.name))
                        .child(div().text_size(px(13.0)).child("Record a podcast, trim a track or mix your next song.")),
                )
                .child(waveform);

            let cards = div().w_full().flex().flex_wrap().gap(px(10.0)).children(
                PICKS.iter().map(|app| {
                    card(app)
                        .flex_1()
                        .min_w(px(240.0))
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .p(px(12.0))
                        .rounded(px(14.0))
                        .bg(t.inset_bg)
                        .child(gpui::img(app.icon.clone()).size(px(48.0)))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(app.name))
                                .child(div().text_size(px(12.0)).text_color(t.fg_muted).child(app.category)),
                        )
                        .child(div().text_color(t.fg_muted).child("›"))
                }),
            );
            discover_panel = discover_panel
                .child(featured)
                .child(section_header(
                    "Explore apps",
                    None,
                    Some(code_pill(nixpkgs_pill, &t).into_any_element()),
                    &t,
                ))
                .child(cards);
        }

        // Declared packages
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

        let inv_body: AnyElement = if visible_pkgs.is_empty() {
            empty_state(
                if all_pkgs.is_empty() {
                    "No packages added yet"
                } else {
                    "No Matching Packages"
                },
                if all_pkgs.is_empty() {
                    "Search above, enter an exact name or import a list."
                } else {
                    "Try a different name or clear the filter."
                },
                &t,
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(visible_pkgs.into_iter().enumerate().map(|(ix, pkg)| {
                    let checked = self.packages.selected.contains(&pkg);
                    let pkg_chk = pkg.clone();
                    let pkg_rm = pkg.clone();
                    let sync_bdg = match sync.state_for(&pkg) {
                        PackageSyncState::Active => badge("ACTIVE", BadgeTone::Ok, &t),
                        PackageSyncState::PendingAdd => badge("PENDING ADD", BadgeTone::Warn, &t),
                        PackageSyncState::DeclaredOnly => badge("DECLARED", BadgeTone::Info, &t),
                    };
                    let v_bdg = self.packages.verify_cache.get(&pkg).map(|vi| {
                        let (lbl, tone) = match vi.status {
                            VerifyStatus::Verified => (
                                if vi.version.is_empty() {
                                    "VERIFIED".into()
                                } else {
                                    format!("VERIFIED v{}", vi.version)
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
                        badge(lbl, tone, &t)
                    });
                    let desc = package_description_for(&pkg, &self.packages.verify_cache);
                    list_row(&t)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(220.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(10.0))
                                .child(checkbox(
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
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(3.0))
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .flex()
                                                .flex_row()
                                                .flex_wrap()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(code_pill(pkg.clone(), &t))
                                                .child(sync_bdg)
                                                .when(overlap_set.contains(&pkg), |d| {
                                                    d.child(badge("BUILT-IN", BadgeTone::Warn, &t))
                                                })
                                                .children(v_bdg),
                                        )
                                        .when_some(desc, |d, ds| {
                                            d.child(
                                                div()
                                                    .w_full()
                                                    .min_w_0()
                                                    .text_size(px(11.5))
                                                    .text_color(t.fg_muted)
                                                    .child(ds),
                                            )
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(6.0))
                                .child(
                                    btn(
                                        format!("pkg-rm-{}", ix),
                                        "Remove",
                                        BtnVariant::Danger,
                                        false,
                                        &t,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let cfg = this.cfg.clone();
                                            let p = pkg_rm.clone();
                                            this.run_save(
                                                None,
                                                move || remove_packages(&cfg, &[p]),
                                                cx,
                                            );
                                        },
                                    )),
                                ),
                        )
                }))
                .into_any_element()
        };

        let mut inv_panel = panel(&t)
            .child(section_header(
                "Your packages",
                Some("Compare your saved selection with the packages on this system."),
                Some(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(code_pill(
                            if filter_txt.is_empty() {
                                format!("{} declared", all_pkgs.len())
                            } else {
                                format!("{}/{} shown", vis_clone.len(), all_pkgs.len())
                            },
                            &t,
                        ))
                        .child(div().w(px(200.0)).child(self.packages.filter_input.clone()))
                        .child(
                            btn("pkg-flt-clr", "Clear", BtnVariant::Secondary, false, &t).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.packages.filter_input.update(cx, |i, cx| i.clear(cx));
                                    cx.notify();
                                }),
                            ),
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
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(
                                btn(
                                    "pkg-sort",
                                    if self.packages.sort_asc { "Sort: A → Z" } else { "Sort: Z → A" },
                                    BtnVariant::Secondary,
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
                                if all_vis_selected { "Unselect Visible" } else { "Select Visible" },
                                BtnVariant::Secondary,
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
                                format!("Remove Selected ({})", sel_count),
                                BtnVariant::Danger,
                                sel_count == 0,
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    let mut list: Vec<String> = this.packages.selected.iter().cloned().collect();
                                    list.sort();
                                    let detail = list.join("\n");
                                    let count = list.len();
                                    this.open_confirm(
                                        "Remove Selected Packages",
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
                                        format!("Prune Built-Ins ({})", cnt),
                                        BtnVariant::Tonal,
                                        false,
                                        &t,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let mut s = red_list.clone();
                                        s.sort();
                                        let det = s.join("\n");
                                        this.open_confirm(
                                            "Prune Redundant Built-In Packages",
                                            format!("Remove {} package(s) already included by StrataOS core/desktop modules?", cnt),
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
                                "Clear All",
                                BtnVariant::Danger,
                                all_pkgs.is_empty(),
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    let doc = this.cached_doc();
                                    let mut dec = list_packages(&doc);
                                    dec.sort();
                                    let count = dec.len();
                                    this.open_confirm(
                                        "Clear All extraPackages",
                                        format!("Remove all {} declared package(s) from strata.extraPackages in manifest.json?", count),
                                        Some(dec.join("\n")),
                                        "Clear All",
                                        true,
                                        ConfirmAction::ClearAllPackages,
                                        cx,
                                    );
                                }),
                            )),
                    ),
            );

        if !invalid_pkgs.is_empty() {
            let cnt = invalid_pkgs.len();
            let preview = invalid_pkgs
                .iter()
                .take(5)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            inv_panel = inv_panel.child(callout(
                BadgeTone::Err,
                format!("{} Verification Issue(s) Will Block NixOS Rebuild", cnt),
                format!("Flagged attributes: {}", preview),
                Some(
                    btn(
                        "pkg-rm-inv",
                        format!("Remove Invalid ({})", cnt),
                        BtnVariant::Danger,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let det = invalid_pkgs.join("\n");
                        this.open_confirm(
                            "Remove Invalid / Broken Packages",
                            format!(
                                "Remove {} failing package attribute(s) from extraPackages?",
                                cnt
                            ),
                            Some(det),
                            format!("Remove ({})", cnt),
                            true,
                            ConfirmAction::RemovePackages {
                                packages: invalid_pkgs.clone(),
                            },
                            cx,
                        );
                    }))
                    .into_any_element(),
                ),
                &t,
            ));
        }
        inv_panel = inv_panel.child(inv_body);

        // Pending removals
        let pending_rm_panel = (!sync.pending_remove.is_empty()).then(|| {
            let rm_all = sync.pending_remove.clone();
            panel(&t)
                .child(section_header(
                    "Removing on the next rebuild",
                    Some(&format!(
                        "Removed from manifest.json compared to {}",
                        sync.baseline_label
                    )),
                    Some(
                        btn(
                            "pkg-rest-all",
                            format!("Restore All ({})", rm_all.len()),
                            BtnVariant::Tonal,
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
                .children(sync.pending_remove.iter().enumerate().map(|(ix, pkg)| {
                    let pr = pkg.clone();
                    list_row(&t)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(code_pill(pkg.clone(), &t))
                                .child(badge("PENDING REMOVAL", BadgeTone::Warn, &t)),
                        )
                        .child(
                            btn(
                                format!("pkg-rest-{}", ix),
                                "Restore",
                                BtnVariant::Tonal,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let cfg = this.cfg.clone();
                                    let p = pr.clone();
                                    this.run_save(None, move || add_packages(&cfg, &[p]), cx);
                                },
                            )),
                        )
                }))
        });

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "Software",
                "Search for software, then rebuild your system to apply the changes.",
                Some(hdr_actions),
                &t,
            ))
            .child(discover_panel)
            .child(self.details("add-by-name", "Add packages by exact name", manual_entry, cx))
            .children(pending_rm_panel)
            .child(inv_panel)
            .into_any_element()
    }
}
