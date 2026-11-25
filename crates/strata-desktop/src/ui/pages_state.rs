//! Declarative State Workspaces: 4. Packages, 5. Selective Persistence, 6. Profiles & Features.

use super::{
    add_stack_page, kv_row, page_shell, responsive_row, run_async_action, run_async_save,
    section_header_row, switch_to_page, trigger_async_package_search, trigger_async_package_verify,
    UiContext,
    two_col_split,
};
use crate::contract::{persistence_presets, schedulers};
use crate::gtk_ffi::*;
use crate::json::JsonValue;
use crate::packages::{
    builtin_package_group, builtin_packages_for_manifest, catalog_description,
    compute_package_sync_for_config, curated_categories, redundant_builtin_packages,
    PackageSyncReport, PackageSyncState, PackageVerifyInfo, VerifyStatus,
};
use crate::state::{
    add_packages, add_persist_path, clear_packages, export_packages_to_file, extract_setup_spec,
    get_persistence_status, import_packages_from_file, list_features, list_packages,
    list_profiles, load_or_default_manifest, parse_package_input, remove_packages,
    remove_persist_path, set_feature, set_persistence_preset, set_profile,
    update_performance_policy, PerformanceTuningSpec, PersistKind, PersistScope,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

// ── 4. Declarative Packages ─────────────────────────────────────────────────

fn labeled_btn(css_class: &str, text: &str) -> Widget {
    let btn = unsafe { gtk_button_new() };
    add_css(btn, css_class);
    unsafe {
        gtk_widget_set_halign(btn, GTK_ALIGN_START);
        gtk_widget_set_valign(btn, GTK_ALIGN_CENTER);
    }
    let lbl = label_single_line(text);
    unsafe { gtk_button_set_child(btn, lbl) };
    btn
}

fn set_labeled_btn_text(btn: Widget, text: &str) {
    if btn.is_null() {
        return;
    }
    let child = unsafe { gtk_widget_get_first_child(btn) };
    if !child.is_null() {
        label_set_text(child, text);
    }
}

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
) -> bool {
    match filter_id {
        "active" => sync.state_for(pkg) == PackageSyncState::Active,
        "pending" => sync.state_for(pkg) == PackageSyncState::PendingAdd,
        "issues" => {
            builtin_overlap.contains(pkg)
                || verify_cache
                    .get(pkg)
                    .is_some_and(|info| info.status.is_issue())
        }
        _ => true,
    }
}

fn filtered_visible_packages(
    ctx: &UiContext,
    all_pkgs: &[String],
    sync: &PackageSyncReport,
    builtin_overlap: &HashSet<String>,
) -> Vec<String> {
    let (filter_text, status_filter, sort_asc, verify_cache) = {
        let st = ctx.state.borrow();
        (
            get_editable_text(st.packages.search_entry)
                .trim()
                .to_ascii_lowercase(),
            st.packages.status_filter.clone(),
            st.packages.sort_asc,
            st.packages.verify_cache.clone(),
        )
    };
    let ordered = sorted_declared_packages(all_pkgs, sort_asc);
    ordered
        .into_iter()
        .filter(|pkg| {
            if !matches_status_filter(pkg, &status_filter, sync, &verify_cache, builtin_overlap) {
                return false;
            }
            if filter_text.is_empty() {
                return true;
            }
            if pkg.to_ascii_lowercase().contains(&filter_text) {
                return true;
            }
            package_description_for(pkg, &verify_cache)
                .is_some_and(|desc| desc.to_ascii_lowercase().contains(&filter_text))
        })
        .collect()
}

pub(super) fn build_page_packages(stack: Widget, ctx: &UiContext) {
    let hdr_actions = box_new(false, 8);
    let verify_btn = labeled_btn("strata-tonal-btn", "Verify Attributes");
    set_tooltip(
        verify_btn,
        "Check every declared extraPackage attribute against the flake's locked nixpkgs",
    );
    let import_btn = button_new("Import...");
    set_tooltip(import_btn, "Import package list from a .txt list, JSON array, or manifest.json");
    let export_btn = button_new("Export...");
    set_tooltip(export_btn, "Export declared extraPackages as .txt or .json");
    let rebuild_cta_btn = primary_button_new("Rebuild & Switch →");
    set_tooltip(rebuild_cta_btn, "Open Lifecycle workspace to build and activate pending package changes");
    set_visible(rebuild_cta_btn, false);
    box_append(hdr_actions, verify_btn);
    box_append(hdr_actions, import_btn);
    box_append(hdr_actions, export_btn);
    box_append(hdr_actions, rebuild_cta_btn);

    let (sw, inner) = page_shell(
        ctx,
        "Declarative Packages",
        "Search locked nixpkgs, verify attributes before rebuilding, manage curated bundles, and sync strata.extraPackages.",
        Some(hdr_actions),
    );

    // 1. Summary Stat Strip
    let summary_box = box_new(false, 10);
    responsive_row(ctx, summary_box, 860, true);
    box_append(inner, summary_box);

    // 2. Discover & Declare Panel
    let discover_panel = panel_box(10);
    box_append(
        discover_panel,
        section_header_row(
            "Declare & Search Nixpkgs",
            Some("Add known nixpkgs attributes directly or search your locked flake nixpkgs revision"),
            None,
        ),
    );
    let add_row = box_new(false, 8);
    let add_entry = entry_new(
        "Declare attributes (e.g. tmux, htop, jq, kdePackages.okular)",
        "",
    );
    set_expand(add_entry, true, false);
    let add_btn = primary_button_new("Add to Manifest");
    box_append(add_row, add_entry);
    box_append(add_row, add_btn);
    box_append(discover_panel, add_row);

    box_append(discover_panel, separator_h());

    let search_nix_row = box_new(false, 8);
    let nix_search_entry = entry_new(
        "Search nixpkgs attribute names (e.g. okular, postgres, nerd-fonts.fira)...",
        "",
    );
    set_expand(nix_search_entry, true, false);
    let nix_search_btn = labeled_btn("strata-tonal-btn", "Search Nixpkgs");
    let nix_clear_btn = button_new("Clear");
    box_append(search_nix_row, nix_search_entry);
    box_append(search_nix_row, nix_search_btn);
    box_append(search_nix_row, nix_clear_btn);
    box_append(discover_panel, search_nix_row);

    let nix_search_status_lbl = muted_label(
        "Tip: Use `scope.prefix` (e.g. `kdePackages.` or `nerd-fonts.jet`) to browse sub-package sets.",
    );
    box_append(discover_panel, nix_search_status_lbl);

    let nix_search_results_box = box_new(true, 6);
    let nix_search_sw = scrolled_page_new(nix_search_results_box);
    unsafe {
        gtk_scrolled_window_set_min_content_height(nix_search_sw, 220);
        gtk_scrolled_window_set_propagate_natural_height(nix_search_sw, 0);
    }
    set_expand(nix_search_sw, true, false);
    set_visible(nix_search_sw, false);
    box_append(discover_panel, nix_search_sw);
    box_append(inner, discover_panel);

    // 3. Curated Package Bundles
    let bundle_panel = panel_box(10);
    let bundle_add_all_btn = labeled_btn("strata-tonal-btn", "Add Bundle");
    box_append(
        bundle_panel,
        section_header_row(
            "Curated Package Bundles",
            Some("Verified non-redundant packages grouped by workflow — excludes built-in base apps"),
            Some(bundle_add_all_btn),
        ),
    );
    let bundle_tabs_box = box_new(true, 0);
    let bundle_meta_lbl = muted_label("");
    let bundle_chips_host = box_new(true, 0);
    box_append(bundle_panel, bundle_tabs_box);
    box_append(bundle_panel, bundle_meta_lbl);
    box_append(bundle_panel, bundle_chips_host);
    box_append(inner, bundle_panel);

    // 4. Configured extraPackages Inventory
    let inv_panel = panel_box(10);
    let filter_controls = box_new(false, 8);
    let count_lbl = code_pill_label("0 declared");
    let search_entry = entry_new("Filter name or description...", "");
    unsafe { gtk_widget_set_size_request(search_entry, 190, -1) };
    let clear_filter_btn = button_new("Clear");
    box_append(filter_controls, count_lbl);
    box_append(filter_controls, search_entry);
    box_append(filter_controls, clear_filter_btn);
    box_append(
        inv_panel,
        section_header_row(
            "Configured extraPackages",
            Some("Declarative packages in manifest.json with sync status and Nix attribute verification"),
            Some(filter_controls),
        ),
    );

    let toolbar_row = box_new(false, 8);
    responsive_row(ctx, toolbar_row, 860, false);

    let filter_flow = flow_box_new(6, 6);
    set_expand(filter_flow, true, false);
    let mut status_filter_btns = Vec::new();
    for (fid, flabel) in [
        ("all", "All"),
        ("active", "Active"),
        ("pending", "Pending"),
        ("issues", "Issues"),
    ] {
        let fbtn = labeled_btn("strata-chip-btn", flabel);
        let ctx_sf = ctx.clone();
        let target_id = fid.to_string();
        connect_clicked(fbtn, move || {
            {
                let mut st = ctx_sf.state.borrow_mut();
                st.packages.status_filter = target_id.clone();
            }
            refresh_packages(&ctx_sf);
        });
        flow_box_append(filter_flow, fbtn);
        status_filter_btns.push((fid.to_string(), fbtn));
    }

    let bulk_flow = flow_box_new(6, 6);
    let sort_btn = labeled_btn("strata-btn", "Sort: A → Z");
    let select_toggle_btn = labeled_btn("strata-btn", "Select Visible");
    let remove_selected_btn = labeled_btn("strata-danger-btn", "Remove Selected (0)");
    let prune_builtins_btn = labeled_btn("strata-tonal-btn", "Prune Built-Ins (0)");
    set_visible(prune_builtins_btn, false);
    let clear_all_btn = danger_button_new("Clear All");
    flow_box_append(bulk_flow, sort_btn);
    flow_box_append(bulk_flow, select_toggle_btn);
    flow_box_append(bulk_flow, remove_selected_btn);
    flow_box_append(bulk_flow, prune_builtins_btn);
    flow_box_append(bulk_flow, clear_all_btn);

    box_append(toolbar_row, filter_flow);
    box_append(toolbar_row, bulk_flow);
    box_append(inv_panel, toolbar_row);

    let issues_banner_box = box_new(true, 6);
    set_visible(issues_banner_box, false);
    box_append(inv_panel, issues_banner_box);

    let list_box = box_new(true, 6);
    box_append(inv_panel, list_box);
    box_append(inner, inv_panel);

    // 5. Pending Removals Panel (hidden unless active generation differs)
    let pending_rm_panel = panel_box(10);
    let pending_rm_box = box_new(true, 6);
    box_append(pending_rm_panel, pending_rm_box);
    set_visible(pending_rm_panel, false);
    box_append(inner, pending_rm_panel);

    // 6. Collapsible Built-In System Packages Reference
    let builtin_host = box_new(true, 10);
    let builtin_disc = disclosure_box(
        "Built-In StrataOS System Packages (Core, Desktop & Active Features)",
        false,
        builtin_host,
    );
    let builtin_panel = panel_box(6);
    box_append(builtin_panel, builtin_disc);
    box_append(inner, builtin_panel);

    {
        let mut st = ctx.state.borrow_mut();
        st.packages.summary_box = summary_box;
        st.packages.rebuild_cta_btn = rebuild_cta_btn;
        st.packages.verify_btn = verify_btn;
        st.packages.add_entry = add_entry;
        st.packages.nix_search_entry = nix_search_entry;
        st.packages.nix_search_btn = nix_search_btn;
        st.packages.nix_search_status_lbl = nix_search_status_lbl;
        st.packages.nix_search_sw = nix_search_sw;
        st.packages.nix_search_results_box = nix_search_results_box;
        st.packages.bundle_tabs_box = bundle_tabs_box;
        st.packages.bundle_meta_lbl = bundle_meta_lbl;
        st.packages.bundle_add_all_btn = bundle_add_all_btn;
        st.packages.bundle_chips_host = bundle_chips_host;
        st.packages.count_lbl = count_lbl;
        st.packages.search_entry = search_entry;
        st.packages.status_filter_btns = status_filter_btns;
        st.packages.sort_btn = sort_btn;
        st.packages.select_toggle_btn = select_toggle_btn;
        st.packages.remove_selected_btn = remove_selected_btn;
        st.packages.prune_builtins_btn = prune_builtins_btn;
        st.packages.clear_all_btn = clear_all_btn;
        st.packages.issues_banner_box = issues_banner_box;
        st.packages.list_box = list_box;
        st.packages.pending_rm_panel = pending_rm_panel;
        st.packages.pending_rm_box = pending_rm_box;
        st.packages.builtin_host = builtin_host;
    }

    // Wire Header Actions
    let ctx_ver = ctx.clone();
    connect_clicked(verify_btn, move || trigger_async_package_verify(&ctx_ver));

    let ctx_imp = ctx.clone();
    connect_clicked(import_btn, move || {
        let win = ctx_imp.state.borrow().window;
        let ctx_cb = ctx_imp.clone();
        open_file_dialog(
            win,
            "Import Package List (.txt, JSON Array, or manifest.json)",
            move |path| {
                let cfg = ctx_cb.state.borrow().cfg.clone();
                let pb = PathBuf::from(path);
                run_async_save(&ctx_cb, None, move || import_packages_from_file(&cfg, &pb));
            },
        );
    });

    let ctx_exp = ctx.clone();
    connect_clicked(export_btn, move || {
        let win = ctx_exp.state.borrow().window;
        let ctx_cb = ctx_exp.clone();
        save_file_dialog(
            win,
            "Export Declared Packages (.txt or .json)",
            "strata-packages.txt",
            move |path| {
                let cfg = ctx_cb.state.borrow().cfg.clone();
                let pb = PathBuf::from(path);
                run_async_action(
                    &ctx_cb,
                    "Exporting declared package list...",
                    None,
                    false,
                    Vec::new(),
                    move || export_packages_to_file(&cfg, &pb),
                );
            },
        );
    });

    let ctx_rb = ctx.clone();
    connect_clicked(rebuild_cta_btn, move || {
        switch_to_page(&ctx_rb, "lifecycle");
    });

    // Wire Direct Add
    let do_add = {
        let ctx_a = ctx.clone();
        move || {
            let (cfg, raw) = {
                let st = ctx_a.state.borrow();
                (st.cfg.clone(), get_editable_text(st.packages.add_entry))
            };
            let items = parse_package_input(&raw);
            run_async_save(&ctx_a, Some(add_entry), move || add_packages(&cfg, &items));
        }
    };
    let do_add_c = do_add.clone();
    connect_clicked(add_btn, move || do_add_c());
    connect_entry_activate(add_entry, move || do_add());

    // Wire Locked Nixpkgs Search
    let do_nix_search = {
        let ctx_s = ctx.clone();
        move || {
            let q = get_editable_text(ctx_s.state.borrow().packages.nix_search_entry);
            trigger_async_package_search(&ctx_s, q);
        }
    };
    let do_nix_search_c = do_nix_search.clone();
    connect_clicked(nix_search_btn, move || do_nix_search_c());
    connect_entry_activate(nix_search_entry, move || do_nix_search());

    let ctx_nc = ctx.clone();
    connect_clicked(nix_clear_btn, move || {
        set_editable_text(nix_search_entry, "");
        {
            let mut st = ctx_nc.state.borrow_mut();
            st.packages.search_seq = st.packages.search_seq.wrapping_add(1);
            st.packages.search_loading = false;
            st.packages.last_search_query.clear();
            st.packages.last_search_hits.clear();
            st.packages.last_search_error = None;
        }
        set_sensitive(nix_search_btn, true);
        refresh_packages(&ctx_nc);
    });

    // Wire Add Entire Bundle
    let ctx_ba = ctx.clone();
    connect_clicked(bundle_add_all_btn, move || {
        let (cfg, cat_id) = {
            let st = ctx_ba.state.borrow();
            (st.cfg.clone(), st.packages.active_category.clone())
        };
        let doc = load_or_default_manifest(&cfg);
        let declared: HashSet<String> = list_packages(&doc).into_iter().collect();
        let Some(cat) = curated_categories()
            .iter()
            .find(|c| c.id == cat_id)
            .or_else(|| curated_categories().first())
        else {
            return;
        };
        let missing: Vec<String> = cat
            .packages
            .iter()
            .filter(|p| !declared.contains(p.attr))
            .map(|p| p.attr.to_string())
            .collect();
        if missing.is_empty() {
            return;
        }
        run_async_save(&ctx_ba, None, move || add_packages(&cfg, &missing));
    });

    // Wire Inventory Filter, Sort & Bulk Operations
    connect_clicked(clear_filter_btn, move || set_editable_text(search_entry, ""));
    let ctx_fc = ctx.clone();
    connect_changed(search_entry, move || {
        if !ctx_fc.refreshing.get() {
            let doc = load_or_default_manifest(&ctx_fc.state.borrow().cfg);
            let cfg = ctx_fc.state.borrow().cfg.clone();
            let sync = compute_package_sync_for_config(&cfg, &doc);
            let declared = list_packages(&doc);
            let overlap: HashSet<String> =
                redundant_builtin_packages(&doc, &declared).into_iter().collect();
            let prev = ctx_fc.refreshing.get();
            ctx_fc.refreshing.set(true);
            refresh_packages_inventory(&ctx_fc, &declared, &sync, &overlap);
            ctx_fc.refreshing.set(prev);
        }
    });

    let ctx_sort = ctx.clone();
    connect_clicked(sort_btn, move || {
        {
            let mut st = ctx_sort.state.borrow_mut();
            st.packages.sort_asc = !st.packages.sort_asc;
        }
        refresh_packages(&ctx_sort);
    });

    let ctx_sel = ctx.clone();
    connect_clicked(select_toggle_btn, move || {
        let cfg = ctx_sel.state.borrow().cfg.clone();
        let doc = load_or_default_manifest(&cfg);
        let all_pkgs = list_packages(&doc);
        let sync = compute_package_sync_for_config(&cfg, &doc);
        let overlap: HashSet<String> =
            redundant_builtin_packages(&doc, &all_pkgs).into_iter().collect();
        let visible = filtered_visible_packages(&ctx_sel, &all_pkgs, &sync, &overlap);
        {
            let mut st = ctx_sel.state.borrow_mut();
            let all_vis_selected = !visible.is_empty()
                && visible.iter().all(|p| st.packages.selected.contains(p));
            if all_vis_selected {
                for p in &visible {
                    st.packages.selected.remove(p);
                }
            } else {
                for p in visible {
                    st.packages.selected.insert(p);
                }
            }
        }
        refresh_packages(&ctx_sel);
    });

    let ctx_rms = ctx.clone();
    connect_clicked(remove_selected_btn, move || {
        let (win, cfg, mut selected) = {
            let st = ctx_rms.state.borrow();
            (
                st.window,
                st.cfg.clone(),
                st.packages.selected.iter().cloned().collect::<Vec<String>>(),
            )
        };
        if selected.is_empty() {
            return;
        }
        selected.sort();
        let detail = selected.join("\n");
        let count = selected.len();
        let ctx_do = ctx_rms.clone();
        show_confirm_modal(
            win,
            "Remove Selected Packages",
            &format!("Remove {} selected package(s) from strata.extraPackages?", count),
            Some(&detail),
            &format!("Remove ({})", count),
            true,
            move || {
                let c = cfg.clone();
                let list = selected.clone();
                run_async_save(&ctx_do, None, move || remove_packages(&c, &list));
            },
            || {},
        );
    });

    let ctx_pr = ctx.clone();
    connect_clicked(prune_builtins_btn, move || {
        let (win, cfg) = {
            let st = ctx_pr.state.borrow();
            (st.window, st.cfg.clone())
        };
        let doc = load_or_default_manifest(&cfg);
        let declared = list_packages(&doc);
        let redundant = redundant_builtin_packages(&doc, &declared);
        if redundant.is_empty() {
            return;
        }
        let detail = redundant.join("\n");
        let count = redundant.len();
        let ctx_do = ctx_pr.clone();
        show_confirm_modal(
            win,
            "Prune Redundant Built-In Packages",
            &format!(
                "Remove {} package(s) already included by StrataOS core/desktop modules?",
                count
            ),
            Some(&detail),
            &format!("Prune ({})", count),
            false,
            move || {
                let c = cfg.clone();
                let list = redundant.clone();
                run_async_save(&ctx_do, None, move || remove_packages(&c, &list));
            },
            || {},
        );
    });

    let ctx_ca = ctx.clone();
    connect_clicked(clear_all_btn, move || {
        let (win, cfg) = {
            let st = ctx_ca.state.borrow();
            (st.window, st.cfg.clone())
        };
        let doc = load_or_default_manifest(&cfg);
        let declared = list_packages(&doc);
        if declared.is_empty() {
            return;
        }
        let mut sorted = declared;
        sorted.sort();
        let detail = sorted.join("\n");
        let count = sorted.len();
        let ctx_do = ctx_ca.clone();
        show_confirm_modal(
            win,
            "Clear All extraPackages",
            &format!(
                "Remove all {} declared package(s) from strata.extraPackages in manifest.json?",
                count
            ),
            Some(&detail),
            "Clear All",
            true,
            move || {
                let c = cfg.clone();
                run_async_save(&ctx_do, None, move || clear_packages(&c));
            },
            || {},
        );
    });

    add_stack_page(stack, sw, "packages", "Packages");
}

pub(super) fn refresh_packages(ctx: &UiContext) {
    let prev_refreshing = ctx.refreshing.get();
    ctx.refreshing.set(true);

    let (cfg, rebuild_cta_btn) = {
        let st = ctx.state.borrow();
        (st.cfg.clone(), st.packages.rebuild_cta_btn)
    };
    let doc = load_or_default_manifest(&cfg);
    let all_pkgs = list_packages(&doc);
    let declared_set: HashSet<String> = all_pkgs.iter().cloned().collect();

    // Prune stale selection & verification cache keys when packages were removed
    {
        let mut st = ctx.state.borrow_mut();
        st.packages.selected.retain(|p| declared_set.contains(p));
        st.packages.verify_cache.retain(|p, _| declared_set.contains(p));
    }

    let sync = compute_package_sync_for_config(&cfg, &doc);
    let builtins = builtin_packages_for_manifest(&doc);
    let overlap_set: HashSet<String> =
        redundant_builtin_packages(&doc, &all_pkgs).into_iter().collect();

    set_visible(rebuild_cta_btn, sync.has_baseline && sync.pending_count() > 0);

    refresh_packages_summary(ctx, &all_pkgs, &sync, builtins.len(), overlap_set.len());
    refresh_packages_search_results(ctx, &cfg, &doc, &declared_set);
    refresh_packages_bundles(ctx, &cfg, &declared_set);
    refresh_packages_inventory(ctx, &all_pkgs, &sync, &overlap_set);
    refresh_packages_pending_removals(ctx, &cfg, &sync);
    refresh_packages_builtins(ctx, &builtins);

    ctx.refreshing.set(prev_refreshing);
}

fn refresh_packages_summary(
    ctx: &UiContext,
    all_pkgs: &[String],
    sync: &PackageSyncReport,
    builtin_count: usize,
    overlap_count: usize,
) {
    let (summary_box, verify_cache, verify_loading) = {
        let st = ctx.state.borrow();
        (
            st.packages.summary_box,
            st.packages.verify_cache.clone(),
            st.packages.verify_loading,
        )
    };
    clear_box(summary_box);

    let declared_sub = if overlap_count > 0 {
        format!("{} already in base OS", overlap_count)
    } else {
        "In strata.extraPackages".into()
    };
    let declared_tone = if overlap_count > 0 { Some("warn") } else { None };
    box_append(
        summary_box,
        stat_tile(
            "DECLARED",
            &format!("{}", all_pkgs.len()),
            &declared_sub,
            declared_tone,
        ),
    );

    let (sync_val, sync_sub, sync_tone) = if !sync.has_baseline {
        (
            "No Baseline".to_string(),
            "All entries await first rebuild".to_string(),
            None,
        )
    } else if sync.pending_count() == 0 {
        (
            format!("{} Active", sync.active.len()),
            "Matches running generation".to_string(),
            Some("ok"),
        )
    } else {
        (
            format!("+{} / -{}", sync.pending_add.len(), sync.pending_remove.len()),
            "Rebuild & Switch to apply".to_string(),
            Some("warn"),
        )
    };
    box_append(
        summary_box,
        stat_tile("GENERATION SYNC", &sync_val, &sync_sub, sync_tone),
    );

    let (ver_val, ver_sub, ver_tone) = if verify_loading {
        (
            "Checking...".to_string(),
            "Evaluating flake nixpkgs".to_string(),
            None,
        )
    } else if all_pkgs.is_empty() {
        (
            "None".to_string(),
            "Declare packages to verify".to_string(),
            None,
        )
    } else if verify_cache.is_empty() {
        (
            "Unchecked".to_string(),
            "Click Verify Attributes".to_string(),
            None,
        )
    } else {
        let checked = all_pkgs
            .iter()
            .filter_map(|p| verify_cache.get(p))
            .collect::<Vec<_>>();
        let issues = checked.iter().filter(|i| i.status.is_issue()).count();
        let ok_n = checked.len().saturating_sub(issues);
        if issues > 0 {
            (
                format!("{} Issue(s)", issues),
                format!("{}/{} verified valid", ok_n, all_pkgs.len()),
                Some("fail"),
            )
        } else if checked.len() < all_pkgs.len() {
            (
                format!("{}/{} OK", ok_n, all_pkgs.len()),
                "Re-verify after recent adds".to_string(),
                Some("warn"),
            )
        } else {
            let unfree = checked.iter().filter(|i| i.unfree).count();
            (
                format!("{}/{} OK", ok_n, all_pkgs.len()),
                if unfree > 0 {
                    format!("{} unfree allowed", unfree)
                } else {
                    "All attributes resolve".to_string()
                },
                Some("ok"),
            )
        }
    };
    box_append(
        summary_box,
        stat_tile("VERIFICATION", &ver_val, &ver_sub, ver_tone),
    );

    box_append(
        summary_box,
        stat_tile(
            "BUILT-IN SUITE",
            &format!("{}", builtin_count),
            "Core, desktop & active features",
            None,
        ),
    );
}

fn refresh_packages_search_results(
    ctx: &UiContext,
    cfg: &crate::config::AppConfig,
    doc: &JsonValue,
    declared_set: &HashSet<String>,
) {
    let (status_lbl, sw, box_w, loading, query, hits, err_msg) = {
        let st = ctx.state.borrow();
        (
            st.packages.nix_search_status_lbl,
            st.packages.nix_search_sw,
            st.packages.nix_search_results_box,
            st.packages.search_loading,
            st.packages.last_search_query.clone(),
            st.packages.last_search_hits.clone(),
            st.packages.last_search_error.clone(),
        )
    };

    clear_box(box_w);

    if loading {
        label_set_text(
            status_lbl,
            &format!("Searching locked nixpkgs for '{}'...", query),
        );
        set_visible(sw, false);
        return;
    }

    if let Some(err) = err_msg {
        label_set_text(status_lbl, &format!("Search note: {}", err));
        set_visible(sw, true);
        box_append(
            box_w,
            empty_state_box("dialog-warning-symbolic", "Nixpkgs Search Notice", &err),
        );
        return;
    }

    if query.is_empty() {
        label_set_text(
            status_lbl,
            "Tip: Use `scope.prefix` (e.g. `kdePackages.` or `nerd-fonts.jet`) to browse sub-package sets.",
        );
        set_visible(sw, false);
        return;
    }

    set_visible(sw, true);
    label_set_text(
        status_lbl,
        &format!(
            "Found {} matching nixpkgs derivation(s) for '{}' (locked flake revision).",
            hits.len(),
            query
        ),
    );

    if hits.is_empty() {
        box_append(
            box_w,
            empty_state_box(
                "system-search-symbolic",
                "No Nixpkgs Derivations Found",
                "Try a broader attribute name or explicit scope prefix like `python3Packages.rich` or `kdePackages.`.",
            ),
        );
        return;
    }

    for hit in hits {
        let row = list_row_box();
        let left = box_new(true, 4);
        set_expand(left, true, false);

        let top = box_new(false, 6);
        box_append(top, code_pill_label(&hit.attr));
        if !hit.version.is_empty() {
            box_append(top, badge_label(&format!("v{}", hit.version), "info"));
        }
        if hit.unfree {
            box_append(top, badge_label("UNFREE", "info"));
        }
        if hit.broken {
            box_append(top, badge_label("BROKEN", "warn"));
        }
        if let Some(grp) = builtin_package_group(doc, &hit.attr) {
            let bdg = badge_label("BUILT-IN", "warn");
            set_tooltip(bdg, &format!("Already installed by StrataOS ({})", grp));
            box_append(top, bdg);
        }
        if declared_set.contains(&hit.attr) {
            box_append(top, badge_label("DECLARED", "ok"));
        }
        box_append(left, top);

        if !hit.description.is_empty() {
            box_append(left, muted_label(&hit.description));
        }
        box_append(row, left);

        if declared_set.contains(&hit.attr) {
            let rm_btn = button_new("Remove");
            let c = cfg.clone();
            let ctx_r = ctx.clone();
            let p = hit.attr.clone();
            connect_clicked(rm_btn, move || {
                let c2 = c.clone();
                let p2 = p.clone();
                run_async_save(&ctx_r, None, move || remove_packages(&c2, &[p2]));
            });
            box_append(row, rm_btn);
        } else {
            let add_btn = tonal_button_new("+ Add");
            let c = cfg.clone();
            let ctx_a = ctx.clone();
            let p = hit.attr.clone();
            connect_clicked(add_btn, move || {
                let c2 = c.clone();
                let p2 = p.clone();
                run_async_save(&ctx_a, None, move || add_packages(&c2, &[p2]));
            });
            box_append(row, add_btn);
        }

        box_append(box_w, row);
    }
}

fn refresh_packages_bundles(
    ctx: &UiContext,
    cfg: &crate::config::AppConfig,
    declared_set: &HashSet<String>,
) {
    let (tabs_box, meta_lbl, add_all_btn, chips_host, active_cat_id) = {
        let st = ctx.state.borrow();
        (
            st.packages.bundle_tabs_box,
            st.packages.bundle_meta_lbl,
            st.packages.bundle_add_all_btn,
            st.packages.bundle_chips_host,
            st.packages.active_category.clone(),
        )
    };

    clear_box(tabs_box);
    let tabs_flow = flow_box_new(6, 6);
    for cat in curated_categories() {
        let in_cat = cat
            .packages
            .iter()
            .filter(|p| declared_set.contains(p.attr))
            .count();
        let tab_btn = chip_button_new(&format!(
            "{} ({}/{})",
            cat.title,
            in_cat,
            cat.packages.len()
        ));
        if cat.id == active_cat_id {
            add_css(tab_btn, "strata-chip-active");
        }
        let ctx_tab = ctx.clone();
        let cid = cat.id.to_string();
        connect_clicked(tab_btn, move || {
            {
                let mut st = ctx_tab.state.borrow_mut();
                st.packages.active_category = cid.clone();
            }
            refresh_packages(&ctx_tab);
        });
        flow_box_append(tabs_flow, tab_btn);
    }
    box_append(tabs_box, tabs_flow);

    let Some(active_cat) = curated_categories()
        .iter()
        .find(|c| c.id == active_cat_id)
        .or_else(|| curated_categories().first())
    else {
        return;
    };

    label_set_text(meta_lbl, active_cat.subtitle);

    let missing_count = active_cat
        .packages
        .iter()
        .filter(|p| !declared_set.contains(p.attr))
        .count();
    if missing_count == 0 {
        set_labeled_btn_text(add_all_btn, "Bundle Complete ✓");
        set_sensitive(add_all_btn, false);
    } else {
        set_labeled_btn_text(add_all_btn, &format!("Add Bundle (+{})", missing_count));
        set_sensitive(add_all_btn, true);
    }

    clear_box(chips_host);
    let chips_flow = flow_box_new(6, 6);
    for pkg in active_cat.packages {
        let is_decl = declared_set.contains(pkg.attr);
        let chip = chip_button_new(&format!(
            "{} {}",
            if is_decl { "✓" } else { "+" },
            pkg.attr
        ));
        if is_decl {
            add_css(chip, "strata-chip-active");
        }
        set_tooltip(
            chip,
            &format!(
                "{}\n{}",
                pkg.description,
                if is_decl {
                    "(Declared — click to remove from extraPackages)"
                } else {
                    "(Click to add to extraPackages)"
                }
            ),
        );
        let c = cfg.clone();
        let ctx_q = ctx.clone();
        let attr = pkg.attr.to_string();
        connect_clicked(chip, move || {
            let c2 = c.clone();
            let a2 = attr.clone();
            if is_decl {
                run_async_save(&ctx_q, None, move || remove_packages(&c2, &[a2]));
            } else {
                run_async_save(&ctx_q, None, move || add_packages(&c2, &[a2]));
            }
        });
        flow_box_append(chips_flow, chip);
    }
    box_append(chips_host, chips_flow);
}

fn update_packages_bulk_controls(
    ctx: &UiContext,
    all_pkgs: &[String],
    visible_pkgs: &[String],
    overlap_count: usize,
) {
    let (
        sort_btn,
        sort_asc,
        select_toggle_btn,
        remove_selected_btn,
        prune_builtins_btn,
        clear_all_btn,
        selected_set,
    ) = {
        let st = ctx.state.borrow();
        (
            st.packages.sort_btn,
            st.packages.sort_asc,
            st.packages.select_toggle_btn,
            st.packages.remove_selected_btn,
            st.packages.prune_builtins_btn,
            st.packages.clear_all_btn,
            st.packages.selected.clone(),
        )
    };

    set_labeled_btn_text(
        sort_btn,
        if sort_asc { "Sort: A → Z" } else { "Sort: Z → A" },
    );

    let all_vis_selected = !visible_pkgs.is_empty()
        && visible_pkgs.iter().all(|p| selected_set.contains(p));
    set_labeled_btn_text(
        select_toggle_btn,
        if all_vis_selected {
            "Unselect Visible"
        } else {
            "Select Visible"
        },
    );
    set_sensitive(select_toggle_btn, !visible_pkgs.is_empty());

    let sel_count = selected_set.len();
    set_labeled_btn_text(
        remove_selected_btn,
        &format!("Remove Selected ({})", sel_count),
    );
    set_sensitive(remove_selected_btn, sel_count > 0);

    set_visible(prune_builtins_btn, overlap_count > 0);
    if overlap_count > 0 {
        set_labeled_btn_text(
            prune_builtins_btn,
            &format!("Prune Built-Ins ({})", overlap_count),
        );
    }

    set_sensitive(clear_all_btn, !all_pkgs.is_empty());
}

fn refresh_packages_inventory(
    ctx: &UiContext,
    all_pkgs: &[String],
    sync: &PackageSyncReport,
    builtin_overlap: &HashSet<String>,
) {
    let (
        cfg,
        count_lbl,
        search_entry,
        status_filter_btns,
        status_filter,
        selected_set,
        verify_cache,
        issues_banner_box,
        list_box,
    ) = {
        let st = ctx.state.borrow();
        (
            st.cfg.clone(),
            st.packages.count_lbl,
            st.packages.search_entry,
            st.packages.status_filter_btns.clone(),
            st.packages.status_filter.clone(),
            st.packages.selected.clone(),
            st.packages.verify_cache.clone(),
            st.packages.issues_banner_box,
            st.packages.list_box,
        )
    };

    let doc = load_or_default_manifest(&cfg);

    // Update status filter chip counts & active styling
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
        .filter(|p| matches_status_filter(p, "issues", sync, &verify_cache, builtin_overlap))
        .count();

    for (fid, fbtn) in status_filter_btns {
        if fid == status_filter {
            add_css(fbtn, "strata-chip-active");
        } else {
            remove_css(fbtn, "strata-chip-active");
        }
        let text = match fid.as_str() {
            "active" => format!("Active ({})", active_n),
            "pending" => format!("Pending ({})", pending_n),
            "issues" => format!("Issues ({})", issues_n),
            _ => format!("All ({})", all_pkgs.len()),
        };
        set_labeled_btn_text(fbtn, &text);
    }

    // Verification Issues Callout Banner
    clear_box(issues_banner_box);
    let invalid_pkgs: Vec<String> = sorted_declared_packages(all_pkgs, true)
        .into_iter()
        .filter(|p| {
            verify_cache
                .get(p)
                .is_some_and(|info| info.status.is_issue())
        })
        .collect();
    if invalid_pkgs.is_empty() {
        set_visible(issues_banner_box, false);
    } else {
        set_visible(issues_banner_box, true);
        let callout = box_new(false, 10);
        add_css(callout, "strata-danger-callout");
        let left = box_new(true, 3);
        set_expand(left, true, false);
        let preview_list: Vec<&str> = invalid_pkgs.iter().take(5).map(|s| s.as_str()).collect();
        let suffix = if invalid_pkgs.len() > 5 {
            format!(" (+{} more)", invalid_pkgs.len() - 5)
        } else {
            String::new()
        };
        box_append(
            left,
            section_label(&format!(
                "{} Verification Issue(s) Will Block NixOS Rebuild",
                invalid_pkgs.len()
            )),
        );
        box_append(
            left,
            muted_label(&format!(
                "Flagged attributes: {}{}",
                preview_list.join(", "),
                suffix
            )),
        );
        let rm_invalid_btn = danger_button_new(&format!("Remove Invalid ({})", invalid_pkgs.len()));
        let ctx_inv = ctx.clone();
        let cfg_inv = cfg.clone();
        let inv_list = invalid_pkgs.clone();
        connect_clicked(rm_invalid_btn, move || {
            let win = ctx_inv.state.borrow().window;
            let detail = inv_list.join("\n");
            let n = inv_list.len();
            let c = cfg_inv.clone();
            let ctx_do = ctx_inv.clone();
            let list = inv_list.clone();
            show_confirm_modal(
                win,
                "Remove Invalid / Broken Packages",
                &format!("Remove {} failing package attribute(s) from extraPackages?", n),
                Some(&detail),
                &format!("Remove ({})", n),
                true,
                move || {
                    let c2 = c.clone();
                    let l2 = list.clone();
                    run_async_save(&ctx_do, None, move || remove_packages(&c2, &l2));
                },
                || {},
            );
        });
        box_append(callout, left);
        box_append(callout, rm_invalid_btn);
        box_append(issues_banner_box, callout);
    }

    // Filtered & Sorted Packages
    let filter_empty = get_editable_text(search_entry).trim().is_empty();
    let visible_pkgs = filtered_visible_packages(ctx, all_pkgs, sync, builtin_overlap);

    label_set_text(
        count_lbl,
        if filter_empty && status_filter == "all" {
            format!("{} declared", all_pkgs.len())
        } else {
            format!("{}/{} shown", visible_pkgs.len(), all_pkgs.len())
        }
        .as_str(),
    );

    update_packages_bulk_controls(ctx, all_pkgs, &visible_pkgs, builtin_overlap.len());

    clear_box(list_box);
    if visible_pkgs.is_empty() {
        let (title, subtitle) = if all_pkgs.is_empty() {
            (
                "No Extra Packages Declared",
                "Enter nixpkgs attributes, search nixpkgs above, click curated bundles, or import a list.",
            )
        } else {
            (
                "No Matching Packages",
                "No declared extraPackages match the current text filter and status chip.",
            )
        };
        box_append(
            list_box,
            empty_state_box("package-x-generic-symbolic", title, subtitle),
        );
        return;
    }

    for pkg in visible_pkgs {
        let row = list_row_box();

        let is_checked = selected_set.contains(&pkg);
        let chk = check_new("", is_checked);
        let overlap_len = builtin_overlap.len();
        let ctx_chk = ctx.clone();
        let pkg_chk = pkg.clone();
        connect_check_toggled(chk, move |active| {
            if ctx_chk.refreshing.get() {
                return;
            }
            {
                let mut st = ctx_chk.state.borrow_mut();
                if active {
                    st.packages.selected.insert(pkg_chk.clone());
                } else {
                    st.packages.selected.remove(&pkg_chk);
                }
            }
            let c = ctx_chk.state.borrow().cfg.clone();
            let d = load_or_default_manifest(&c);
            let all = list_packages(&d);
            let s = compute_package_sync_for_config(&c, &d);
            let ov: HashSet<String> = redundant_builtin_packages(&d, &all).into_iter().collect();
            let vis = filtered_visible_packages(&ctx_chk, &all, &s, &ov);
            update_packages_bulk_controls(&ctx_chk, &all, &vis, overlap_len);
        });
        box_append(row, chk);

        let info_col = box_new(true, 4);
        set_expand(info_col, true, false);
        let top_badges = box_new(false, 6);
        box_append(top_badges, code_pill_label(&pkg));

        match sync.state_for(&pkg) {
            PackageSyncState::Active => box_append(top_badges, badge_label("ACTIVE", "ok")),
            PackageSyncState::PendingAdd => {
                box_append(top_badges, badge_label("PENDING ADD", "warn"))
            }
            PackageSyncState::DeclaredOnly => {
                box_append(top_badges, badge_label("DECLARED", "info"))
            }
        }

        if builtin_overlap.contains(&pkg) {
            let bdg = badge_label("BUILT-IN", "warn");
            if let Some(grp) = builtin_package_group(&doc, &pkg) {
                set_tooltip(
                    bdg,
                    &format!("Already shipped by StrataOS ({}) — redundant in extraPackages", grp),
                );
            }
            box_append(top_badges, bdg);
        }

        if let Some(vinfo) = verify_cache.get(&pkg) {
            let (vtxt, vtone) = match vinfo.status {
                VerifyStatus::Verified => (
                    if vinfo.version.is_empty() {
                        "VERIFIED".to_string()
                    } else {
                        format!("VERIFIED v{}", vinfo.version)
                    },
                    "ok",
                ),
                VerifyStatus::Broken => (VerifyStatus::Broken.label().to_string(), "warn"),
                VerifyStatus::NotDerivation => {
                    (VerifyStatus::NotDerivation.label().to_string(), "fail")
                }
                VerifyStatus::NotFound => (VerifyStatus::NotFound.label().to_string(), "fail"),
            };
            box_append(top_badges, badge_label(&vtxt, vtone));
            if vinfo.status == VerifyStatus::Verified && vinfo.unfree {
                box_append(top_badges, badge_label("UNFREE", "info"));
            }
        }
        box_append(info_col, top_badges);

        if let Some(desc) = package_description_for(&pkg, &verify_cache) {
            box_append(info_col, muted_label(&desc));
        }

        box_append(row, info_col);

        let rm_btn = danger_button_new("Remove");
        let c = cfg.clone();
        let ctx_r = ctx.clone();
        let p_rm = pkg.clone();
        connect_clicked(rm_btn, move || {
            let c2 = c.clone();
            let p2 = p_rm.clone();
            run_async_save(&ctx_r, None, move || remove_packages(&c2, &[p2]));
        });
        box_append(row, rm_btn);

        box_append(list_box, row);
    }
}

fn refresh_packages_pending_removals(
    ctx: &UiContext,
    cfg: &crate::config::AppConfig,
    sync: &PackageSyncReport,
) {
    let (panel, box_w) = {
        let st = ctx.state.borrow();
        (st.packages.pending_rm_panel, st.packages.pending_rm_box)
    };
    clear_box(box_w);

    if sync.pending_remove.is_empty() {
        set_visible(panel, false);
        return;
    }

    set_visible(panel, true);
    let restore_all_btn = tonal_button_new(&format!("Restore All ({})", sync.pending_remove.len()));
    let c_all = cfg.clone();
    let ctx_all = ctx.clone();
    let all_rm = sync.pending_remove.clone();
    connect_clicked(restore_all_btn, move || {
        let c2 = c_all.clone();
        let list = all_rm.clone();
        run_async_save(&ctx_all, None, move || add_packages(&c2, &list));
    });

    box_append(
        box_w,
        section_header_row(
            "Pending Removals (Still Active Until Rebuild)",
            Some(&format!(
                "Removed from manifest.json compared to {}",
                sync.baseline_label
            )),
            Some(restore_all_btn),
        ),
    );

    for pkg in &sync.pending_remove {
        let row = list_row_box();
        let pill = code_pill_label(pkg);
        let bdg = badge_label("PENDING REMOVAL", "warn");
        let spacer = box_new(false, 0);
        set_expand(spacer, true, false);
        let restore_btn = tonal_button_new("Restore");
        let c = cfg.clone();
        let ctx_r = ctx.clone();
        let p = pkg.clone();
        connect_clicked(restore_btn, move || {
            let c2 = c.clone();
            let p2 = p.clone();
            run_async_save(&ctx_r, None, move || add_packages(&c2, &[p2]));
        });
        box_append(row, pill);
        box_append(row, bdg);
        box_append(row, spacer);
        box_append(row, restore_btn);
        box_append(box_w, row);
    }
}

fn refresh_packages_builtins(
    ctx: &UiContext,
    builtins: &[crate::packages::BuiltinPackage],
) {
    let host = ctx.state.borrow().packages.builtin_host;
    clear_box(host);

    let mut grouped: BTreeMap<&'static str, Vec<&crate::packages::BuiltinPackage>> = BTreeMap::new();
    for item in builtins {
        grouped.entry(item.group).or_default().push(item);
    }

    for (group_name, items) in grouped {
        let sec = inset_box(8);
        box_append(
            sec,
            section_header_row(
                group_name,
                Some(&format!("{} built-in system package(s)", items.len())),
                None,
            ),
        );
        let flow = flow_box_new(6, 6);
        for item in items {
            let pill = code_pill_label(item.attr);
            set_tooltip(pill, item.description);
            flow_box_append(flow, pill);
        }
        box_append(sec, flow);
        box_append(host, sec);
    }
}

// ── 5. Selective Persistence (/persist vs Ephemeral /) ──────────────────────

pub(super) fn build_page_persistence(stack: Widget, ctx: &UiContext) {
    let (sw, inner) = page_shell(
        ctx,
        "Selective Persistence",
        "StrataOS boots with a clean ephemeral tmpfs root (/). Only paths backed by /persist survive reboots.",
        None,
    );

    // Visual Ephemeral vs Persistent Clarity Strip
    let persist_zone = box_new(true, 4);
    add_css(persist_zone, "strata-zone-persist");
    let pz_top = box_new(false, 8);
    box_append(pz_top, badge_label("SURVIVES REBOOT", "ok"));
    box_append(pz_top, code_pill_label("/persist (Btrfs)"));
    box_append(persist_zone, pz_top);
    box_append(
        persist_zone,
        muted_label(
            "Declaratively bind-mounted directories & files plus Btrfs CoW snapshots. Protected across every reboot.",
        ),
    );

    let eph_zone = box_new(true, 4);
    add_css(eph_zone, "strata-zone-ephemeral");
    let ez_top = box_new(false, 8);
    box_append(ez_top, badge_label("WIPED ON REBOOT", "warn"));
    box_append(ez_top, code_pill_label("/ (tmpfs)"));
    box_append(eph_zone, ez_top);
    box_append(
        eph_zone,
        muted_label(
            "Stateless root filesystem & untracked home files. Resets cleanly on reboot to eliminate configuration drift.",
        ),
    );
    box_append(inner, two_col_split(ctx, persist_zone, eph_zone, 12, 760));

    // Controls Strip: Base Tier Preset + Add Custom Rule
    let preset_panel = panel_box(10);
    let p_row = box_new(false, 8);
    let preset_dd = dropdown_new(persistence_presets(), 1);
    let preset_btn = primary_button_new("Apply Preset");
    box_append(p_row, preset_dd);
    box_append(p_row, preset_btn);
    box_append(
        preset_panel,
        section_header_row(
            "Base Persistence Tier",
            Some("Controls the built-in bind-mount set before custom rules below"),
            Some(p_row),
        ),
    );
    let preset_desc = muted_label(
        "minimal: core identity & user folders  |  workstation: + Flatpak & fwupd  |  developer: + Podman, Docker & libvirt",
    );
    box_append(preset_panel, preset_desc);

    box_append(preset_panel, separator_h());

    box_append(
        preset_panel,
        section_header_row(
            "Add Custom Persistent Path",
            Some("Bind-mount an additional directory or file from /persist"),
            None,
        ),
    );
    let a_row = box_new(false, 8);
    let scope_dd = dropdown_new(&["User (~/)", "System (/)"], 0);
    let kind_dd = dropdown_new(&["Directory", "File"], 0);
    let path_entry = entry_new("e.g. Workspace or .config/app (or /srv/data)", "");
    set_expand(path_entry, true, false);
    let add_btn = primary_button_new("Add Rule");
    box_append(a_row, scope_dd);
    box_append(a_row, kind_dd);
    box_append(a_row, path_entry);
    box_append(a_row, add_btn);
    box_append(preset_panel, a_row);
    box_append(inner, preset_panel);

    let lists_box = box_new(true, 14);
    box_append(inner, lists_box);

    {
        let mut st = ctx.state.borrow_mut();
        st.persist.preset_dd = preset_dd;
        st.persist.preset_desc_lbl = preset_desc;
        st.persist.scope_dd = scope_dd;
        st.persist.kind_dd = kind_dd;
        st.persist.path_entry = path_entry;
        st.persist.lists_box = lists_box;
    }

    let ctx_pr = ctx.clone();
    connect_clicked(preset_btn, move || {
        let (cfg, idx) = {
            let st = ctx_pr.state.borrow();
            (st.cfg.clone(), dropdown_selected(st.persist.preset_dd))
        };
        if let Some(&preset) = persistence_presets().get(idx) {
            run_async_save(&ctx_pr, None, move || set_persistence_preset(&cfg, preset));
        }
    });

    let ctx_ad = ctx.clone();
    connect_clicked(add_btn, move || {
        let (cfg, s_idx, k_idx, path) = {
            let st = ctx_ad.state.borrow();
            (
                st.cfg.clone(),
                dropdown_selected(st.persist.scope_dd),
                dropdown_selected(st.persist.kind_dd),
                get_editable_text(st.persist.path_entry),
            )
        };
        let scope = if s_idx == 1 {
            PersistScope::System
        } else {
            PersistScope::User
        };
        let kind = if k_idx == 1 {
            PersistKind::File
        } else {
            PersistKind::Directory
        };
        run_async_save(&ctx_ad, Some(path_entry), move || {
            add_persist_path(&cfg, scope, kind, &path)
        });
    });

    add_stack_page(stack, sw, "persistence", "Persistence");
}

pub(super) fn refresh_persistence(ctx: &UiContext) {
    let (cfg, preset_dd, lists_box) = {
        let st = ctx.state.borrow();
        (st.cfg.clone(), st.persist.preset_dd, st.persist.lists_box)
    };
    let doc = load_or_default_manifest(&cfg);
    let ps = get_persistence_status(&cfg, &doc);
    if let Some(idx) = persistence_presets().iter().position(|&p| p == ps.preset) {
        dropdown_set_selected(preset_dd, idx);
    }

    clear_box(lists_box);

    let build_group_panel = |title: &str,
                             scope: PersistScope,
                             kind: PersistKind,
                             items: Vec<String>,
                             prefix: &str|
     -> Widget {
        let card = panel_box(8);
        let count_pill = code_pill_label(&format!("{} rule(s)", items.len()));
        box_append(card, section_header_row(title, None, Some(count_pill)));
        if items.is_empty() {
            box_append(
                card,
                empty_state_box(
                    "folder-symbolic",
                    "No Custom Rules",
                    "Only base tier paths are active for this category.",
                ),
            );
        } else {
            for item in items {
                let row = list_row_box();
                let lbl = code_pill_label(&format!("{}{}", prefix, item));
                let tag = badge_label("PERSISTENT", "ok");
                let spacer = box_new(false, 0);
                set_expand(spacer, true, false);
                let rm_btn = danger_button_new("Remove");
                let c = cfg.clone();
                let ctx_r = ctx.clone();
                connect_clicked(rm_btn, move || {
                    let c2 = c.clone();
                    let it2 = item.clone();
                    run_async_save(&ctx_r, None, move || {
                        remove_persist_path(&c2, scope, kind, &it2)
                    });
                });
                box_append(row, lbl);
                box_append(row, tag);
                box_append(row, spacer);
                box_append(row, rm_btn);
                box_append(card, row);
            }
        }
        card
    };

    // 2-Column Layout: User (~/) Rules on Left, System (/) Rules on Right
    let user_col = box_new(true, 12);
    box_append(
        user_col,
        build_group_panel(
            "User Directories (~/ → /persist)",
            PersistScope::User,
            PersistKind::Directory,
            ps.user_directories,
            "~/",
        ),
    );
    box_append(
        user_col,
        build_group_panel(
            "User Files (~/ → /persist)",
            PersistScope::User,
            PersistKind::File,
            ps.user_files,
            "~/",
        ),
    );

    let sys_col = box_new(true, 12);
    box_append(
        sys_col,
        build_group_panel(
            "System Directories (/ → /persist)",
            PersistScope::System,
            PersistKind::Directory,
            ps.system_directories,
            "",
        ),
    );
    box_append(
        sys_col,
        build_group_panel(
            "System Files (/ → /persist)",
            PersistScope::System,
            PersistKind::File,
            ps.system_files,
            "",
        ),
    );

    box_append(lists_box, two_col_split(ctx, user_col, sys_col, 16, 760));
}

// ── 6. Profiles & Subsystem Features ────────────────────────────────────────

pub(super) fn build_page_profiles_features(stack: Widget, ctx: &UiContext) {
    let (sw, inner) = page_shell(
        ctx,
        "Profiles & Subsystem Features",
        "Select hardware role profile, sched_ext BPF scheduling policy, GPU shader cache quotas, and declarative features.",
        None,
    );

    let prof_panel = panel_box(10);
    box_append(
        prof_panel,
        section_header_row(
            "Hardware-Aware Role Profile",
            Some("Tunes scheduler defaults, power management, and desktop stack"),
            None,
        ),
    );
    let profiles_box = box_new(true, 10);
    box_append(prof_panel, profiles_box);
    box_append(inner, prof_panel);

    // 2-Column Lower Split: Subsystem Features | Performance Engine
    let feat_panel = panel_box(10);
    box_append(
        feat_panel,
        section_header_row(
            "Subsystem Features",
            Some("Toggle optional OS modules declaratively"),
            None,
        ),
    );
    let features_box = box_new(true, 8);
    box_append(feat_panel, features_box);

    let perf_panel = panel_box(10);
    let perf_save = primary_button_new("Save Tuning");
    box_append(
        perf_panel,
        section_header_row(
            "Performance Engine",
            Some("sched_ext BPF scheduler & shader cache limits"),
            Some(perf_save),
        ),
    );
    let perf_tuning_sw = switch_new(true);
    let perf_sched_dd = dropdown_new(schedulers(), 0);
    let perf_shader_spin = spin_new(1.0, 64.0, 1.0, 4.0);
    let perf_nix_iso_sw = switch_new(true);
    let perf_gamemode_sw = switch_new(false);
    let perf_thermald_sw = switch_new(false);
    let perf_irq_sw = switch_new(false);
    let perf_oomd_spin = spin_new(50.0, 95.0, 5.0, 80.0);
    box_append(perf_panel, kv_row("Performance Tuning", perf_tuning_sw));
    box_append(perf_panel, kv_row("sched_ext Scheduler", perf_sched_dd));
    box_append(perf_panel, kv_row("Shader Cache Max (GiB)", perf_shader_spin));
    box_append(perf_panel, kv_row("Nix Daemon Cgroup Isolation", perf_nix_iso_sw));
    box_append(perf_panel, kv_row("Feral GameMode", perf_gamemode_sw));
    box_append(perf_panel, kv_row("Intel Thermald", perf_thermald_sw));
    box_append(perf_panel, kv_row("IRQ Balance", perf_irq_sw));
    box_append(perf_panel, kv_row("OOMD PSI Pressure Limit (%)", perf_oomd_spin));

    box_append(inner, two_col_split(ctx, feat_panel, perf_panel, 16, 780));

    {
        let mut st = ctx.state.borrow_mut();
        st.profiles.profiles_box = profiles_box;
        st.profiles.features_box = features_box;
        st.profiles.perf_tuning_sw = perf_tuning_sw;
        st.profiles.perf_sched_dd = perf_sched_dd;
        st.profiles.perf_shader_spin = perf_shader_spin;
        st.profiles.perf_nix_iso_sw = perf_nix_iso_sw;
        st.profiles.perf_gamemode_sw = perf_gamemode_sw;
        st.profiles.perf_thermald_sw = perf_thermald_sw;
        st.profiles.perf_irq_sw = perf_irq_sw;
        st.profiles.perf_oomd_spin = perf_oomd_spin;
    }

    let ctx_ps = ctx.clone();
    connect_clicked(perf_save, move || {
        let (cfg, spec) = {
            let st = ctx_ps.state.borrow();
            let sched_idx = dropdown_selected(st.profiles.perf_sched_dd);
            let scheduler = schedulers().get(sched_idx).copied().unwrap_or("auto").to_string();
            (
                st.cfg.clone(),
                PerformanceTuningSpec {
                    tuning: switch_get(st.profiles.perf_tuning_sw),
                    scheduler,
                    shader_cache_max_gib: spin_get_int(st.profiles.perf_shader_spin) as i64,
                    nix_daemon_isolation: switch_get(st.profiles.perf_nix_iso_sw),
                    gamemode: switch_get(st.profiles.perf_gamemode_sw),
                    thermald: switch_get(st.profiles.perf_thermald_sw),
                    irqbalance: switch_get(st.profiles.perf_irq_sw),
                    oomd_memory_pressure_limit: spin_get_int(st.profiles.perf_oomd_spin) as i64,
                },
            )
        };
        run_async_save(&ctx_ps, None, move || {
            update_performance_policy(&cfg, &spec)
        });
    });

    add_stack_page(stack, sw, "profiles", "Profiles & Features");
}

pub(super) fn refresh_profiles_features(ctx: &UiContext) {
    let (
        cfg,
        prof_box,
        feat_box,
        tun_sw,
        sched_dd,
        sh_spin,
        nix_iso_sw,
        gm_sw,
        th_sw,
        irq_sw,
        oomd_spin,
    ) = {
        let st = ctx.state.borrow();
        (
            st.cfg.clone(),
            st.profiles.profiles_box,
            st.profiles.features_box,
            st.profiles.perf_tuning_sw,
            st.profiles.perf_sched_dd,
            st.profiles.perf_shader_spin,
            st.profiles.perf_nix_iso_sw,
            st.profiles.perf_gamemode_sw,
            st.profiles.perf_thermald_sw,
            st.profiles.perf_irq_sw,
            st.profiles.perf_oomd_spin,
        )
    };
    let doc = load_or_default_manifest(&cfg);

    clear_box(prof_box);
    let grid = unsafe { gtk_grid_new() };
    unsafe {
        gtk_grid_set_row_spacing(grid, 10);
        gtk_grid_set_column_spacing(grid, 10);
        gtk_grid_set_column_homogeneous(grid, 1);
    }
    for (idx, p) in list_profiles(&doc).into_iter().enumerate() {
        let card = inset_box(8);
        if p.active {
            add_css(card, "strata-panel-active");
        }
        let top = box_new(false, 8);
        let t_lbl = label_markup_single_line(&format!("<b>{}</b>", escape_markup(p.title)));
        set_expand(t_lbl, true, false);
        box_append(top, t_lbl);
        box_append(top, code_pill_label(p.scheduler));
        if p.active {
            box_append(top, badge_label("ACTIVE", "ok"));
        } else {
            let btn = tonal_button_new("Select");
            let id = p.id;
            let c = cfg.clone();
            let ctx_p = ctx.clone();
            connect_clicked(btn, move || {
                let c2 = c.clone();
                run_async_save(&ctx_p, None, move || set_profile(&c2, id));
            });
            box_append(top, btn);
        }
        box_append(card, top);
        box_append(card, muted_label(p.summary));

        let col = (idx % 2) as i32;
        let row = (idx / 2) as i32;
        unsafe { gtk_grid_attach(grid, card, col, row, 1, 1) };
    }
    box_append(prof_box, grid);

    clear_box(feat_box);
    for f in list_features(&doc) {
        let row = list_row_box();
        let txt = box_new(true, 2);
        box_append(txt, label_markup_single_line(&format!("<b>{}</b>", escape_markup(f.name))));
        box_append(txt, muted_label(f.description));
        set_expand(txt, true, false);
        let sw = switch_new(f.enabled);
        let fname = f.name;
        let ctx_f = ctx.clone();
        connect_switch_active(sw, move |active| {
            if ctx_f.refreshing.get() {
                return;
            }
            let c = ctx_f.state.borrow().cfg.clone();
            run_async_save(&ctx_f, None, move || set_feature(&c, fname, active));
        });
        box_append(row, txt);
        box_append(row, sw);
        box_append(feat_box, row);
    }

    let spec = extract_setup_spec(&doc);
    switch_set(tun_sw, spec.perf_tuning);
    if let Some(idx) = schedulers().iter().position(|&s| s == spec.perf_scheduler) {
        dropdown_set_selected(sched_dd, idx);
    }
    spin_set_val(sh_spin, spec.shader_cache_max_gib as f64);
    switch_set(nix_iso_sw, spec.nix_daemon_isolation);
    switch_set(gm_sw, spec.gamemode);
    switch_set(th_sw, spec.thermald);
    switch_set(irq_sw, spec.irqbalance);
    spin_set_val(oomd_spin, spec.oomd_memory_pressure_limit as f64);
}
