//! Declarative State Workspaces: 4. Packages, 5. Selective Persistence, 6. Profiles & Features.

use super::{
    add_stack_page, kv_row, page_shell, run_async_save, section_header_row, two_col_split,
    UiContext,
};
use crate::contract::{persistence_presets, schedulers};
use crate::gtk_ffi::*;
use crate::state::{
    add_packages, add_persist_path, extract_setup_spec, get_persistence_status, list_features,
    list_packages, list_profiles, load_or_default_manifest, remove_packages, remove_persist_path,
    set_feature, set_persistence_preset, set_profile, update_performance_policy,
    PerformanceTuningSpec, PersistKind, PersistScope,
};

// ── 4. Declarative Packages ─────────────────────────────────────────────────

pub(super) fn build_page_packages(stack: Widget, ctx: &UiContext) {
    let (sw, inner) = page_shell(
        ctx,
        "Declarative Packages",
        "Declare system-wide Nix packages in manifest.json (strata.extraPackages). Changes activate on next Rebuild.",
        None,
    );

    // Unified Declare Bar + Quick Catalog
    let add_panel = panel_box(10);
    box_append(
        add_panel,
        section_header_row(
            "Declare Package Attributes",
            Some("Enter space or comma-separated nixpkgs attribute names"),
            None,
        ),
    );
    let add_row = box_new(false, 8);
    let add_entry = entry_new("e.g. ripgrep fd htop jq tmux", "");
    set_expand(add_entry, true, false);
    let add_btn = primary_button_new("Add to Manifest");
    box_append(add_row, add_entry);
    box_append(add_row, add_btn);
    box_append(add_panel, add_row);

    let quick_row = box_new(false, 8);
    let quick_lbl = muted_single_line("Quick add:");
    unsafe { gtk_widget_set_valign(quick_lbl, GTK_ALIGN_CENTER) };
    let quick_flow = flow_box_new(6, 6);
    set_expand(quick_flow, true, false);
    box_append(quick_row, quick_lbl);
    for qpkg in ["ripgrep", "fd", "htop", "jq", "tmux", "fzf", "neovim"] {
        let qb = chip_button_new(&format!("+ {}", qpkg));
        let ctx_q = ctx.clone();
        let pkg_name = qpkg.to_string();
        connect_clicked(qb, move || {
            let cfg = ctx_q.state.borrow().cfg.clone();
            let p = pkg_name.clone();
            run_async_save(&ctx_q, None, move || add_packages(&cfg, &[p]));
        });
        flow_box_append(quick_flow, qb);
    }
    box_append(quick_row, quick_flow);
    box_append(add_panel, quick_row);
    box_append(inner, add_panel);

    // Inventory Panel
    let inv_panel = panel_box(10);
    let filter_controls = box_new(false, 8);
    let count_lbl = code_pill_label("0 declared");
    let search_entry = entry_new("Filter declared packages...", "");
    unsafe { gtk_widget_set_size_request(search_entry, 170, -1) };
    let clear_btn = button_new("Clear");
    box_append(filter_controls, count_lbl);
    box_append(filter_controls, search_entry);
    box_append(filter_controls, clear_btn);
    box_append(
        inv_panel,
        section_header_row(
            "Configured extraPackages",
            Some("Sorted declarative package inventory in manifest.json"),
            Some(filter_controls),
        ),
    );
    let list_box = box_new(true, 6);
    box_append(inv_panel, list_box);
    box_append(inner, inv_panel);

    {
        let mut st = ctx.state.borrow_mut();
        st.packages.add_entry = add_entry;
        st.packages.search_entry = search_entry;
        st.packages.count_lbl = count_lbl;
        st.packages.list_box = list_box;
    }

    let do_add = {
        let ctx_a = ctx.clone();
        move || {
            let (cfg, raw) = {
                let st = ctx_a.state.borrow();
                (st.cfg.clone(), get_editable_text(st.packages.add_entry))
            };
            let items: Vec<String> = raw
                .split(|c: char| c.is_whitespace() || c == ',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            run_async_save(&ctx_a, Some(add_entry), move || add_packages(&cfg, &items));
        }
    };
    let do_add_c = do_add.clone();
    connect_clicked(add_btn, move || do_add_c());
    connect_entry_activate(add_entry, move || do_add());

    connect_clicked(clear_btn, move || set_editable_text(search_entry, ""));
    let ctx_fc = ctx.clone();
    connect_changed(search_entry, move || {
        if !ctx_fc.refreshing.get() {
            refresh_packages(&ctx_fc);
        }
    });

    add_stack_page(stack, sw, "packages", "Packages");
}

pub(super) fn refresh_packages(ctx: &UiContext) {
    let (cfg, list_box, search_entry, count_lbl) = {
        let st = ctx.state.borrow();
        (
            st.cfg.clone(),
            st.packages.list_box,
            st.packages.search_entry,
            st.packages.count_lbl,
        )
    };
    clear_box(list_box);
    let doc = load_or_default_manifest(&cfg);
    let all_pkgs = list_packages(&doc);
    let filter = get_editable_text(search_entry).trim().to_ascii_lowercase();
    let pkgs: Vec<String> = all_pkgs
        .iter()
        .filter(|p| filter.is_empty() || p.to_ascii_lowercase().contains(&filter))
        .cloned()
        .collect();

    label_set_text(
        count_lbl,
        if filter.is_empty() {
            format!("{} declared", all_pkgs.len())
        } else {
            format!("{}/{} matching", pkgs.len(), all_pkgs.len())
        }
        .as_str(),
    );

    if pkgs.is_empty() {
        let (title, subtitle) = if filter.is_empty() {
            (
                "No Extra Packages Declared",
                "Enter nixpkgs attributes or use the quick-add chips above to declare packages.",
            )
        } else {
            (
                "No Matching Packages",
                "No configured extraPackages match the current filter.",
            )
        };
        box_append(
            list_box,
            empty_state_box("package-x-generic-symbolic", title, subtitle),
        );
        return;
    }

    for pkg in pkgs {
        let row = list_row_box();
        let pill = code_pill_label(&pkg);
        let spacer = box_new(false, 0);
        set_expand(spacer, true, false);
        let rm_btn = danger_button_new("Remove");
        let c = cfg.clone();
        let ctx_r = ctx.clone();
        connect_clicked(rm_btn, move || {
            let c2 = c.clone();
            let p2 = pkg.clone();
            run_async_save(&ctx_r, None, move || remove_packages(&c2, &[p2]));
        });
        box_append(row, pill);
        box_append(row, spacer);
        box_append(row, rm_btn);
        box_append(list_box, row);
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
