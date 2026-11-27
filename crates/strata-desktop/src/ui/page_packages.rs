//! Workspace 4: Declarative Packages (`packages`).

use super::design_system::{
    badge, btn, btn_click, callout, checkbox, code_pill, empty_state, inset_box, list_row,
    metric_tile, page_header, panel, section_header, BadgeTone, BtnVariant,
};
use super::state::{ConfirmAction, ModalState, PathTarget, WorkerMsg};
use super::StrataApp;
use crate::lifecycle::check_flake_inputs;
use crate::nix_profiles::{discover_nix_profiles, list_profile_packages, profile_add_package};
use crate::packages::{
    builtin_package_group, builtin_packages_for_manifest, catalog_description,
    compute_package_sync_for_config, curated_categories, find_profile_package_overlaps,
    inspect_package_metadata, redundant_builtin_packages, PackageSyncReport, PackageSyncState,
    PackageVerifyInfo, VerifyStatus,
};
use crate::schema::is_valid_pkg_attr;
use crate::state::{add_packages, list_packages, parse_package_input, remove_packages};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};
use std::collections::{BTreeMap, HashMap, HashSet};

fn sorted_declared_packages(declared: &[String], sort_asc: bool) -> Vec<String> {
    let mut out = declared.to_vec();
    out.sort_by(|a, b| {
        let ord = a
            .to_ascii_lowercase()
            .cmp(&b.to_ascii_lowercase())
            .then_with(|| a.cmp(b));
        if sort_asc {
            ord
        } else {
            ord.reverse()
        }
    });
    out
}

fn package_description_for(
    pkg: &str,
    verify_cache: &HashMap<String, PackageVerifyInfo>,
) -> Option<String> {
    if let Some(info) = verify_cache.get(pkg) {
        if !info.description.trim().is_empty() {
            return Some(info.description.clone());
        }
    }
    catalog_description(pkg).map(|s| s.to_string())
}

fn matches_status_filter(
    pkg: &str,
    filter_id: &str,
    sync: &PackageSyncReport,
    verify_cache: &HashMap<String, PackageVerifyInfo>,
    builtin_overlap: &HashSet<String>,
    profile_overlaps: &BTreeMap<String, Vec<String>>,
) -> bool {
    match filter_id {
        "active" => sync.state_for(pkg) == PackageSyncState::Active,
        "pending" => sync.state_for(pkg) == PackageSyncState::PendingAdd,
        "issues" => {
            builtin_overlap.contains(pkg)
                || profile_overlaps.contains_key(pkg)
                || verify_cache.get(pkg).is_some_and(|i| i.status.is_issue())
        }
        _ => true,
    }
}

impl StrataApp {
    pub(super) fn refresh_packages_state(&mut self, cx: &mut Context<Self>) {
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

        // Scan Nix profiles and run `nix profile list --json` OFF the GPUI UI thread.
        self.packages.profile_scan_seq = self.packages.profile_scan_seq.wrapping_add(1);
        let seq = self.packages.profile_scan_seq;
        cx.notify();
        self.run_bg(
            move || {
                let profiles = discover_nix_profiles();
                let active_prof = profiles
                    .iter()
                    .find(|p| p.is_active)
                    .or_else(|| profiles.first());
                let active_name = active_prof.map(|p| p.name.clone()).unwrap_or_default();
                let active_path = active_prof.map(|p| p.path.clone());
                let mut cache = Vec::new();
                for p in &profiles {
                    if let Ok(pkgs) = list_profile_packages(&p.path) {
                        if !pkgs.is_empty() {
                            cache.push((p.name.clone(), pkgs));
                        }
                    }
                }
                (active_name, active_path, cache)
            },
            move |this, (active_name, active_path, cache), cx| {
                if this.packages.profile_scan_seq != seq {
                    return;
                }
                this.packages.active_profile_name = active_name;
                this.packages.active_profile_path = active_path;
                this.packages.profile_pkgs_cache = cache;
                cx.notify();
            },
            cx,
        );
    }

    pub(super) fn action_add_declared_packages(&mut self, cx: &mut Context<Self>) {
        let raw = self.packages.add_input.read(cx).text().to_string();
        let items = parse_package_input(&raw);
        let cfg = self.cfg.clone();
        let clr = Some(self.packages.add_input.clone());
        self.run_save(clr, move || add_packages(&cfg, &items), cx);
    }

    fn inspect_package_async(&mut self, attr: String, cx: &mut Context<Self>) {
        let cfg = self.cfg.clone();
        let profile_pkgs = self.packages.profile_pkgs_cache.clone();
        self.set_status(true, format!("Inspecting metadata for '{}'...", attr), cx);
        self.run_bg(
            move || inspect_package_metadata(&cfg, &attr),
            move |this, res, cx| match res {
                Ok(info) => {
                    let mut body = format!(
                        "Attribute:   {}\nVersion:     {}\nLicense:     {}\nMain Binary: {}\nOutputs:     {}\nUnfree:      {}\nBroken:      {}\n",
                        info.attr,
                        if info.version.is_empty() { "—" } else { &info.version },
                        if info.license.is_empty() { "—" } else { &info.license },
                        if info.main_program.is_empty() { "—" } else { &info.main_program },
                        if info.outputs.is_empty() { "out".into() } else { info.outputs.join(", ") },
                        if info.unfree { "yes" } else { "no" },
                        if info.broken { "yes" } else { "no" },
                    );
                    if !info.homepage.is_empty() {
                        body.push_str(&format!("Homepage:    {}\n", info.homepage));
                    }
                    if !info.store_path.is_empty() {
                        body.push_str(&format!("Store Path:  {}\n", info.store_path));
                    }
                    if !info.description.is_empty() {
                        body.push_str(&format!("\nDescription:\n  {}\n", info.description));
                    }
                    let matching: Vec<String> = profile_pkgs
                        .iter()
                        .filter(|(_, pkgs)| {
                            pkgs.iter().any(|p| {
                                crate::nix_profiles::profile_pkg_matches_declared_attr(p, &info.attr)
                            })
                        })
                        .map(|(n, _)| n.clone())
                        .collect();
                    if !matching.is_empty() {
                        body.push_str(&format!("\nNix Profiles: Installed in {}\n", matching.join(", ")));
                    }
                    if !info.dependencies.is_empty() {
                        body.push_str(&format!(
                            "\nDirect Runtime References ({}):\n",
                            info.dependencies.len()
                        ));
                        for dep in &info.dependencies {
                            body.push_str(&format!("  • {}\n", dep));
                        }
                    }
                    this.active_modal = Some(ModalState::Info {
                        title: format!("Package Metadata: {}", info.attr),
                        subtitle: if info.version.is_empty() {
                            info.attr.clone()
                        } else {
                            format!("{} v{}", info.attr, info.version)
                        },
                        body,
                    });
                    cx.notify();
                }
                Err(e) => this.set_status(false, e, cx),
            },
            cx,
        );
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
        let builtins = builtin_packages_for_manifest(&doc);
        let overlap_set: HashSet<String> = redundant_builtin_packages(&doc, &all_pkgs)
            .into_iter()
            .collect();
        let prof_overlaps =
            find_profile_package_overlaps(&all_pkgs, &self.packages.profile_pkgs_cache);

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
                    "Verify Attributes"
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

        // 1. Summary Tiles
        let (sync_val, sync_sub, sync_tone): (String, &'static str, BadgeTone) =
            if !sync.has_baseline {
                (
                    "No Baseline".into(),
                    "All entries await first rebuild",
                    BadgeTone::Muted,
                )
            } else if sync.pending_count() == 0 {
                (
                    format!("{} Active", sync.active.len()),
                    "Matches running generation",
                    BadgeTone::Ok,
                )
            } else {
                (
                    format!(
                        "+{} / -{}",
                        sync.pending_add.len(),
                        sync.pending_remove.len()
                    ),
                    "Rebuild & Switch to apply",
                    BadgeTone::Warn,
                )
            };

        let (ver_val, ver_sub, ver_tone) = if self.packages.verify_loading {
            (
                "Checking...".into(),
                "Evaluating flake nixpkgs".into(),
                BadgeTone::Info,
            )
        } else if all_pkgs.is_empty() {
            (
                "None".into(),
                "Declare packages to verify".into(),
                BadgeTone::Muted,
            )
        } else if self.packages.verify_cache.is_empty() {
            (
                "Unchecked".into(),
                "Click Verify Attributes".into(),
                BadgeTone::Muted,
            )
        } else {
            let checked: Vec<_> = all_pkgs
                .iter()
                .filter_map(|p| self.packages.verify_cache.get(p))
                .collect();
            let issues = checked.iter().filter(|i| i.status.is_issue()).count();
            let ok_n = checked.len().saturating_sub(issues);
            if issues > 0 {
                (
                    format!("{} Issue(s)", issues),
                    format!("{}/{} verified", ok_n, all_pkgs.len()),
                    BadgeTone::Err,
                )
            } else if checked.len() < all_pkgs.len() {
                (
                    format!("{}/{} OK", ok_n, all_pkgs.len()),
                    "Re-verify recent adds".into(),
                    BadgeTone::Warn,
                )
            } else {
                (
                    format!("{}/{} OK", ok_n, all_pkgs.len()),
                    "All attributes resolve".into(),
                    BadgeTone::Ok,
                )
            }
        };

        let summary_row = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(12.0))
            .child(metric_tile(
                "DECLARED",
                all_pkgs.len().to_string(),
                if overlap_set.is_empty() {
                    "In strata.extraPackages".into()
                } else {
                    format!("{} already in base OS", overlap_set.len())
                },
                if overlap_set.is_empty() {
                    BadgeTone::Info
                } else {
                    BadgeTone::Warn
                },
                &t,
            ))
            .child(metric_tile(
                "GENERATION SYNC",
                sync_val,
                sync_sub,
                sync_tone,
                &t,
            ))
            .child(metric_tile("VERIFICATION", ver_val, ver_sub, ver_tone, &t))
            .child(metric_tile(
                "BUILT-IN SUITE",
                builtins.len().to_string(),
                "Core, desktop & active features",
                BadgeTone::Muted,
                &t,
            ));

        // 2. Discover & Declare Panel
        let mut discover_panel = panel(&t)
            .child(section_header(
                "Declare & Search Nixpkgs",
                Some("Add system packages to manifest.json, search locked nixpkgs, or install into your active Nix profile"),
                Some(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(code_pill(nixpkgs_pill, &t))
                        .child(
                            btn("pkg-flake-upd", "Flake Updates →", BtnVariant::Tonal, false, &t)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.switch_to_page("lifecycle", cx);
                                })),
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
                    .flex_row()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w(px(220.0)).child(self.packages.add_input.clone()))
                    .child(
                        btn("pkg-add-btn", "Add to Manifest", BtnVariant::Primary, false, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.action_add_declared_packages(cx);
                            })),
                    ),
            )
            .child(super::design_system::separator(&t))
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
                        if self.packages.search_loading { "Searching..." } else { "Search Nixpkgs" },
                        BtnVariant::Tonal,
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
            let active_prof_name = self.packages.active_profile_name.clone();
            let active_prof_path = self.packages.active_profile_path.clone();
            discover_panel = discover_panel
                .child(div().text_size(px(11.5)).text_color(t.fg_muted).child(format!(
                    "Found {} matching derivation(s) for '{}' (locked flake revision).",
                    self.packages.last_search_hits.len(),
                    self.packages.last_search_query
                )))
                .when(self.packages.last_search_hits.is_empty(), |d| {
                    d.child(empty_state(
                        "No Nixpkgs Derivations Found",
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
                            .children(self.packages.last_search_hits.iter().enumerate().map(|(ix, hit)| {
                                let attr_insp = hit.attr.clone();
                                let attr_add = hit.attr.clone();
                                let attr_prof = hit.attr.clone();
                                let is_decl = declared_set.contains(&hit.attr);
                                list_row(&t)
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(220.0))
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
                                            .when(!hit.description.is_empty(), |d| {
                                                d.child(div().w_full().min_w_0().text_size(px(11.5)).text_color(t.fg_muted).child(hit.description.clone()))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .flex()
                                            .flex_row()
                                            .flex_wrap()
                                            .gap(px(6.0))
                                            .child(
                                                btn(format!("pks-in-{}", ix), "Inspect", BtnVariant::Secondary, false, &t)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.inspect_package_async(attr_insp.clone(), cx);
                                                    })),
                                            )
                                            .when_some(active_prof_path.clone(), |d, pp| {
                                                let apn = if active_prof_name.is_empty() {
                                                    "profile".to_string()
                                                } else {
                                                    active_prof_name.clone()
                                                };
                                                let ap = attr_prof.clone();
                                                d.child(
                                                    btn(format!("pks-np-{}", ix), format!("+ {}", apn), BtnVariant::Secondary, false, &t)
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            let cfg = this.cfg.clone();
                                                            let pp2 = pp.clone();
                                                            let ap2 = ap.clone();
                                                            this.spawn_worker(
                                                                &format!("Installing '{}' into Nix profile...", ap2),
                                                                move |tx| {
                                                                    let res = profile_add_package(&cfg, &pp2, &ap2, &mut |ev| {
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
                                            })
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

        // 3. Curated Bundles Panel
        let active_cat = curated_categories()
            .iter()
            .find(|c| c.id == self.packages.active_category)
            .or_else(|| curated_categories().first());
        let bundle_panel = if let Some(cat) = active_cat {
            let missing: Vec<String> = cat
                .packages
                .iter()
                .filter(|p| !declared_set.contains(p.attr))
                .map(|p| p.attr.to_string())
                .collect();
            let miss_n = missing.len();
            panel(&t)
                .child(section_header(
                    "Curated Package Bundles",
                    Some("Verified non-redundant packages grouped by workflow — excludes built-in base apps"),
                    Some(
                        btn_click(
                            "pkg-bnd-all",
                            if miss_n == 0 {
                                "Bundle Complete ✓".into()
                            } else {
                                format!("Add Bundle (+{})", miss_n)
                            },
                            BtnVariant::Tonal,
                            miss_n == 0,
                            &t,
                            cx.listener(move |this, _, _, cx| {
                                let cfg = this.cfg.clone();
                                let list = missing.clone();
                                this.run_save(None, move || add_packages(&cfg, &list), cx);
                            }),
                        )
                        .into_any_element(),
                    ),
                    &t,
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(curated_categories().iter().map(|c| {
                            let in_cat = c.packages.iter().filter(|p| declared_set.contains(p.attr)).count();
                            let active = c.id == cat.id;
                            let cid = c.id.to_string();
                            btn(
                                format!("pkg-cat-{}", c.id),
                                format!("{} ({}/{})", c.title, in_cat, c.packages.len()),
                                if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle },
                                false,
                                &t,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.packages.active_category = cid.clone();
                                cx.notify();
                            }))
                        })),
                )
                .child(div().text_size(px(12.0)).text_color(t.fg_muted).child(cat.subtitle))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(cat.packages.iter().map(|pkg| {
                            let is_decl = declared_set.contains(pkg.attr);
                            let attr = pkg.attr.to_string();
                            btn(
                                format!("pkg-chip-{}", pkg.attr),
                                format!("{} {}", if is_decl { "✓" } else { "+" }, pkg.attr),
                                if is_decl { BtnVariant::ChipActive } else { BtnVariant::ChipIdle },
                                false,
                                &t,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let cfg = this.cfg.clone();
                                let a = attr.clone();
                                if is_decl {
                                    this.run_save(None, move || remove_packages(&cfg, &[a]), cx);
                                } else {
                                    this.run_save(None, move || add_packages(&cfg, &[a]), cx);
                                }
                            }))
                        })),
                )
        } else {
            panel(&t)
        };

        // 4. Configured extraPackages Inventory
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
                if !matches_status_filter(
                    pkg,
                    &self.packages.status_filter,
                    &sync,
                    &self.packages.verify_cache,
                    &overlap_set,
                    &prof_overlaps,
                ) {
                    return false;
                }
                if filter_txt.is_empty() {
                    return true;
                }
                pkg.to_ascii_lowercase().contains(&filter_txt)
                    || package_description_for(pkg, &self.packages.verify_cache)
                        .is_some_and(|d| d.to_ascii_lowercase().contains(&filter_txt))
            })
            .collect();

        let active_n = all_pkgs
            .iter()
            .filter(|p| sync.state_for(p) == PackageSyncState::Active)
            .count();
        let pending_n = all_pkgs
            .iter()
            .filter(|p| sync.state_for(p) == PackageSyncState::PendingAdd)
            .count();
        let issues_n = all_pkgs
            .iter()
            .filter(|p| {
                matches_status_filter(
                    p,
                    "issues",
                    &sync,
                    &self.packages.verify_cache,
                    &overlap_set,
                    &prof_overlaps,
                )
            })
            .count();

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
                    "No Extra Packages Declared"
                } else {
                    "No Matching Packages"
                },
                if all_pkgs.is_empty() {
                    "Enter nixpkgs attributes, search nixpkgs above, click curated bundles, or import a list."
                } else {
                    "No declared extraPackages match the current text filter and status chip."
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
                    let pkg_ins = pkg.clone();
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
                                                .when_some(
                                                    prof_overlaps.get(&pkg).cloned(),
                                                    |d, profs| {
                                                        d.child(badge(
                                                            format!(
                                                                "IN PROFILE ({})",
                                                                profs.join(", ")
                                                            ),
                                                            BadgeTone::Warn,
                                                            &t,
                                                        ))
                                                    },
                                                )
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
                                        format!("pkg-insp-{}", ix),
                                        "Inspect",
                                        BtnVariant::Secondary,
                                        false,
                                        &t,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.inspect_package_async(pkg_ins.clone(), cx);
                                        },
                                    )),
                                )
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
                "Configured extraPackages",
                Some("Declarative packages in manifest.json with sync status, profile overlap & Nix verification"),
                Some(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(code_pill(
                            if filter_txt.is_empty() && self.packages.status_filter == "all" {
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
                            .children(
                                [
                                    ("all", format!("All ({})", all_pkgs.len())),
                                    ("active", format!("Active ({})", active_n)),
                                    ("pending", format!("Pending ({})", pending_n)),
                                    ("issues", format!("Issues ({})", issues_n)),
                                ]
                                .into_iter()
                                .map(|(fid, flbl)| {
                                    let active = self.packages.status_filter == fid;
                                    let tgt = fid.to_string();
                                    btn(
                                        format!("pkg-sf-{}", fid),
                                        flbl,
                                        if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle },
                                        false,
                                        &t,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.packages.status_filter = tgt.clone();
                                        cx.notify();
                                    }))
                                }),
                            ),
                    )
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
        } else if !prof_overlaps.is_empty() {
            inv_panel = inv_panel.child(callout(
                BadgeTone::Warn,
                format!("{} PROFILE OVERLAP(S)", prof_overlaps.len()),
                format!(
                    "{} declared extraPackage(s) also exist imperatively inside user Nix profiles. Manage duplicates in Nix Profiles.",
                    prof_overlaps.len()
                ),
                Some(
                    btn("pkg-open-np", "Nix Profiles →", BtnVariant::Tonal, false, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.switch_to_page("nix_profiles", cx);
                        }))
                        .into_any_element(),
                ),
                &t,
            ));
        }
        inv_panel = inv_panel.child(inv_body);

        // 5. Pending Removals Panel
        let pending_rm_panel = (!sync.pending_remove.is_empty()).then(|| {
            let rm_all = sync.pending_remove.clone();
            panel(&t)
                .child(section_header(
                    "Pending Removals (Still Active Until Rebuild)",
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

        // 6. Collapsible Nix Profile Packages Cross-View
        let mut prof_panel = panel(&t).child(section_header(
            "User Nix Profile Packages (Imperative Profiles)",
            Some("Promote imperatively installed profile packages into declarative system extraPackages"),
            Some(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.0))
                    .child(
                        btn("pkg-np-jump", "Open Nix Profiles →", BtnVariant::Tonal, false, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.switch_to_page("nix_profiles", cx);
                            })),
                    )
                    .child(
                        btn(
                            "pkg-np-tog",
                            if self.packages.show_profile_crossref { "Hide" } else { "Show" },
                            BtnVariant::Secondary,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.packages.show_profile_crossref =
                                !this.packages.show_profile_crossref;
                            cx.notify();
                        })),
                    )
                    .into_any_element(),
            ),
            &t,
        ));
        if self.packages.show_profile_crossref {
            if self.packages.profile_pkgs_cache.is_empty() {
                prof_panel = prof_panel.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.fg_muted)
                        .child("No packages installed in user Nix profiles."),
                );
            } else {
                for (prof_name, pkgs) in &self.packages.profile_pkgs_cache {
                    let sec = inset_box(&t)
                        .child(section_header(
                            format!("Profile: {}", prof_name),
                            Some(&format!("{} package(s)", pkgs.len())),
                            None,
                            &t,
                        ))
                        .children(pkgs.iter().enumerate().map(|(ix, pkg)| {
                            let promo_attr =
                                crate::nix_profiles::promote_attr_from_profile_pkg(pkg);
                            let in_sys = declared_set.contains(&promo_attr);
                            let valid = is_valid_pkg_attr(&promo_attr);
                            let pa = promo_attr.clone();
                            list_row(&t)
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(200.0))
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(code_pill(pkg.element_name.clone(), &t))
                                        .when(!pkg.version.is_empty(), |d| {
                                            d.child(badge(
                                                format!("v{}", pkg.version),
                                                BadgeTone::Info,
                                                &t,
                                            ))
                                        })
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(140.0))
                                                .font_family("JetBrains Mono")
                                                .text_size(px(11.0))
                                                .text_color(t.fg_muted)
                                                .child(pkg.attr_path.clone()),
                                        ),
                                )
                                .when(in_sys, |d| {
                                    d.child(badge("ALSO DECLARED", BadgeTone::Warn, &t))
                                })
                                .when(!in_sys && valid, |d| {
                                    d.child(
                                        btn(
                                            format!("pkg-prom-{}-{}", prof_name, ix),
                                            "Promote to System",
                                            BtnVariant::Tonal,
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
                        }));
                    prof_panel = prof_panel.child(sec);
                }
            }
        }

        // 7. Collapsible Built-In Packages Reference
        let mut bi_panel = panel(&t).child(section_header(
            "Built-In StrataOS System Packages (Core, Desktop & Active Features)",
            Some(&format!(
                "{} packages included automatically by modules",
                builtins.len()
            )),
            Some(
                btn(
                    "pkg-bi-tog",
                    if self.packages.show_builtins {
                        "Hide"
                    } else {
                        "Show"
                    },
                    BtnVariant::Secondary,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.packages.show_builtins = !this.packages.show_builtins;
                    cx.notify();
                }))
                .into_any_element(),
            ),
            &t,
        ));
        if self.packages.show_builtins {
            let mut grouped: BTreeMap<&'static str, Vec<&crate::packages::BuiltinPackage>> =
                BTreeMap::new();
            for item in &builtins {
                grouped.entry(item.group).or_default().push(item);
            }
            for (grp, items) in grouped {
                bi_panel = bi_panel.child(
                    inset_box(&t)
                        .child(section_header(
                            grp,
                            Some(&format!("{} package(s)", items.len())),
                            None,
                            &t,
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(6.0))
                                .children(items.into_iter().map(|i| code_pill(i.attr, &t))),
                        ),
                );
            }
        }

        // 8. Package Operation History
        let mut hist_panel = panel(&t).child(section_header(
            "Package Operation History",
            None,
            Some(
                btn(
                    "pkg-hist-tog",
                    if self.packages.show_history {
                        "Hide"
                    } else {
                        "Show"
                    },
                    BtnVariant::Secondary,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.packages.show_history = !this.packages.show_history;
                    cx.notify();
                }))
                .into_any_element(),
            ),
            &t,
        ));
        if self.packages.show_history {
            let recs = self.cached_history_for_categories(&["packages", "nix_profiles"], 12);
            if recs.is_empty() {
                hist_panel = hist_panel.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.fg_muted)
                        .child("No package or Nix profile operations recorded yet."),
                );
            } else {
                hist_panel = hist_panel.children(recs.into_iter().map(|r| {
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
                            .child(code_pill(r.category, &t))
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
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "Declarative Packages",
                "Search locked nixpkgs, inspect package metadata & dependencies, manage curated bundles, and sync with Nix profiles.",
                Some(hdr_actions),
                &t,
            ))
            .child(summary_row)
            .child(discover_panel)
            .child(bundle_panel)
            .child(inv_panel)
            .children(pending_rm_panel)
            .child(prof_panel)
            .child(bi_panel)
            .child(hist_panel)
            .into_any_element()
    }
}
