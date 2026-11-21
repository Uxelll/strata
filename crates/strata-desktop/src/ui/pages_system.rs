//! System Workspaces: 1. Overview & State Pipeline, 2. System Lifecycle, 3. Diagnostics & Drift Auditor.

use super::{
    add_stack_page, page_shell, responsive_row, run_async_save, section_header_row, set_status,
    spawn_background_task, switch_to_page, trigger_async_diagnostics, two_col_split, UiContext,
    WorkerMsg,
};
use crate::doctor::DiagnosticsReport;
use crate::gtk_ffi::*;
use crate::lifecycle::{
    build_and_preview_closure, check_flake_inputs, clean_system, get_manifest_diff,
    get_system_status, list_generations, rebuild_direct, rollback_generation, update_flake_lock,
    CleanRetention, PendingState,
};
use crate::state::{
    add_persist_path, initialize_manifest_from_template, restore_manifest_from_backup, PersistKind,
    PersistScope,
};
use crate::theme::get_theme;

// ── 1. Overview & Declarative State Pipeline ────────────────────────────────

pub(super) fn build_page_overview(stack: Widget, ctx: &UiContext) {
    let quick_actions = box_new(false, 8);
    let rb_btn = primary_button_new("Rebuild & Preview");
    let ctx_rb = ctx.clone();
    connect_clicked(rb_btn, move || switch_to_page(&ctx_rb, "lifecycle"));
    let dg_btn = tonal_button_new("Health Audit");
    let ctx_dg = ctx.clone();
    connect_clicked(dg_btn, move || {
        switch_to_page(&ctx_dg, "diagnostics");
        trigger_async_diagnostics(&ctx_dg, false, false, false, None);
    });
    box_append(quick_actions, dg_btn);
    box_append(quick_actions, rb_btn);

    let (sw, inner) = page_shell(
        ctx,
        "System Overview",
        "Declarative state pipeline comparing desired manifest.json, pending changes, and the active NixOS generation.",
        Some(quick_actions),
    );
    let body = box_new(true, 16);
    box_append(inner, body);
    ctx.state.borrow_mut().overview.container = body;
    add_stack_page(stack, sw, "overview", "Overview");
}

pub(super) fn refresh_overview(ctx: &UiContext) {
    let (container, cfg, win) = {
        let st = ctx.state.borrow();
        (st.overview.container, st.cfg.clone(), st.window)
    };
    clear_box(container);

    let status = get_system_status(&cfg);
    let diff_res = get_manifest_diff(&cfg);
    let active_theme = get_theme(&status.palette);

    // ── 3-Stage Declarative State Clarity Pipeline ──────────────────────────
    let pipeline = box_new(false, 12);
    responsive_row(ctx, pipeline, 760, true);

    // Stage 1: Desired State (manifest.json)
    let st1 = box_new(true, 8);
    add_css(st1, "strata-stage-card");
    let (s1_cls, s1_badge_txt, s1_badge_tone) = if status.manifest_valid {
        ("strata-stage-ok", "VALID v2", "ok")
    } else if !status.manifest_exists {
        ("strata-stage-warn", "MISSING", "warn")
    } else {
        ("strata-stage-fail", "INVALID", "fail")
    };
    add_css(st1, s1_cls);
    let s1_top = box_new(false, 8);
    let s1_eyebrow = eyebrow_label("1 · DESIRED MANIFEST");
    set_expand(s1_eyebrow, true, false);
    box_append(s1_top, s1_eyebrow);
    box_append(s1_top, badge_label(s1_badge_txt, s1_badge_tone));
    box_append(st1, s1_top);
    let s1_val = label_single_line(&status.hostname);
    add_css(s1_val, "strata-stat-val");
    box_append(st1, s1_val);
    box_append(
        st1,
        muted_label(&format!(
            "User {} · Profile {} · Kernel {}",
            status.username, status.profile, status.kernel_track
        )),
    );
    if !status.manifest_exists {
        let init_btn = primary_button_new("Initialize manifest.json");
        let ctx_init = ctx.clone();
        let c = cfg.clone();
        connect_clicked(init_btn, move || {
            let c2 = c.clone();
            run_async_save(&ctx_init, None, move || {
                initialize_manifest_from_template(&c2)
            });
        });
        box_append(st1, init_btn);
    }

    // Stage 2: Pending Changes (Active Generation / Recorded Rebuild / .bak fallback)
    let st2 = box_new(true, 8);
    add_css(st2, "strata-stage-card");
    let (s2_cls, s2_badge_txt, s2_badge_tone, s2_val_txt, s2_sub) = match &diff_res {
        Ok(d) => match d.pending_state {
            PendingState::RebuildNeeded => (
                "strata-stage-warn",
                "REBUILD NEEDED",
                "warn",
                format!("{} pending", d.changes.len().max(1)),
                d.reason.clone(),
            ),
            PendingState::RebootRequired => (
                "strata-stage-warn",
                "REBOOT NEEDED",
                "warn",
                "Staged (--boot)".to_string(),
                d.reason.clone(),
            ),
            PendingState::Synced => (
                "strata-stage-ok",
                "SYNCED",
                "ok",
                "0 pending".to_string(),
                d.reason.clone(),
            ),
            PendingState::NoBaseline => (
                "strata-stage-primary",
                "BASELINE",
                "info",
                "Initial".to_string(),
                d.reason.clone(),
            ),
        },
        Err(e) => (
            "strata-stage-fail",
            "ERROR",
            "fail",
            "Unavailable".to_string(),
            e.clone(),
        ),
    };
    add_css(st2, s2_cls);
    let s2_top = box_new(false, 8);
    let s2_eyebrow = eyebrow_label("2 · PENDING CHANGES");
    set_expand(s2_eyebrow, true, false);
    box_append(s2_top, s2_eyebrow);
    box_append(s2_top, badge_label(s2_badge_txt, s2_badge_tone));
    box_append(st2, s2_top);
    let s2_val = label_single_line(&s2_val_txt);
    add_css(s2_val, "strata-stat-val");
    box_append(st2, s2_val);
    box_append(st2, muted_label(&s2_sub));

    // Stage 3: Activated System Generation
    let st3 = box_new(true, 8);
    add_css(st3, "strata-stage-card");
    add_css(st3, "strata-stage-primary");
    let s3_top = box_new(false, 8);
    let s3_eyebrow = eyebrow_label("3 · ACTIVATED SYSTEM");
    set_expand(s3_eyebrow, true, false);
    box_append(s3_top, s3_eyebrow);
    box_append(s3_top, badge_label("LIVE", "info"));
    box_append(st3, s3_top);
    let s3_val = label_single_line(&format!("Gen {}", status.current_generation));
    add_css(s3_val, "strata-stat-val");
    box_append(st3, s3_val);
    box_append(
        st3,
        muted_label(&format!(
            "Persistence: {} · {} Btrfs snapshot(s)",
            status.persistence_preset, status.snapshot_count
        )),
    );

    box_append(pipeline, st1);
    box_append(pipeline, st2);
    box_append(pipeline, st3);
    box_append(container, pipeline);

    if !status.manifest_valid && !status.manifest_errors.is_empty() {
        let err_panel = box_new(false, 10);
        add_css(err_panel, "strata-danger-callout");
        box_append(err_panel, badge_label("SCHEMA ERROR", "fail"));
        let err_lbl = label_new(&status.manifest_errors.join("; "));
        unsafe { gtk_label_set_wrap(err_lbl, 1) };
        set_expand(err_lbl, true, false);
        box_append(err_panel, err_lbl);
        box_append(container, err_panel);
    }

    // ── 2-Column Workbench Body: Pending Diff Table | System Inspector ──────
    let left_col = panel_box(12);
    let diff_actions = box_new(false, 8);
    let mut has_diff_action = false;
    let baseline_sub = match &diff_res {
        Ok(d) => format!(
            "Target: {} · Baseline: {}",
            cfg.manifest_path.value.display(),
            d.source.label()
        ),
        Err(_) => format!("Target: {}", cfg.manifest_path.value.display()),
    };
    if let Ok(ref d) = diff_res {
        if d.pending_state == PendingState::RebuildNeeded {
            let rb_now = primary_button_new("Rebuild & Switch");
            let ctx_rb = ctx.clone();
            connect_clicked(rb_now, move || switch_to_page(&ctx_rb, "lifecycle"));
            box_append(diff_actions, rb_now);
            has_diff_action = true;
        }
        if d.has_backup {
            let rev_btn = danger_button_new("Restore .bak");
            let ctx_rev = ctx.clone();
            let c = cfg.clone();
            connect_clicked(rev_btn, move || {
                let c2 = c.clone();
                let ctx2 = ctx_rev.clone();
                show_confirm_modal(
                    win,
                    "Restore Backup Manifest",
                    "Overwrite manifest.json with manifest.json.bak?",
                    None,
                    "Restore Backup",
                    true,
                    move || {
                        let c3 = c2.clone();
                        run_async_save(&ctx2, None, move || restore_manifest_from_backup(&c3));
                    },
                    || {},
                );
            });
            box_append(diff_actions, rev_btn);
            has_diff_action = true;
        }
    }
    box_append(
        left_col,
        section_header_row(
            "Pending Manifest Diff",
            Some(&baseline_sub),
            if has_diff_action {
                Some(diff_actions)
            } else {
                None
            },
        ),
    );

    match diff_res {
        Ok(diff) => match diff.pending_state {
            PendingState::NoBaseline => {
                box_append(
                    left_col,
                    empty_state_box(
                        "document-properties-symbolic",
                        "No Baseline Snapshot Yet",
                        &diff.reason,
                    ),
                );
            }
            PendingState::Synced => {
                box_append(
                    left_col,
                    empty_state_box(
                        "emblem-ok-symbolic",
                        "Manifest Synchronized",
                        &diff.reason,
                    ),
                );
            }
            PendingState::RebootRequired if diff.changes.is_empty() => {
                box_append(
                    left_col,
                    empty_state_box(
                        "system-reboot-symbolic",
                        "Staged for Next Boot",
                        &diff.reason,
                    ),
                );
            }
            PendingState::RebuildNeeded | PendingState::RebootRequired => {
                box_append(left_col, muted_label(&diff.reason));
                for ch in diff.changes {
                    let row = list_row_box();
                    let col = box_new(true, 4);
                    set_expand(col, true, false);
                    let krow = box_new(false, 8);
                    box_append(krow, code_pill_label(&ch.key));
                    box_append(col, krow);
                    let before_lbl = muted_label(&format!("− {}", ch.before));
                    add_css(before_lbl, "strata-mono");
                    let after_lbl = label_new(&format!("+ {}", ch.after));
                    add_css(after_lbl, "strata-mono");
                    box_append(col, before_lbl);
                    box_append(col, after_lbl);
                    box_append(row, col);
                    box_append(left_col, row);
                }
            }
        },
        Err(e) => box_append(left_col, muted_label(&e)),
    }

    // Right Column: Contextual System Inspector & Quick Navigation
    let right_col = box_new(true, 14);
    let insp = panel_box(10);
    box_append(
        insp,
        section_header_row(
            "System Inspector",
            Some("Resolved runtime & manifest metadata"),
            None,
        ),
    );
    let meta_rows: Vec<(&str, String)> = vec![
        ("Distribution", format!("{} {}", status.distro, status.version)),
        ("Hostname / User", format!("{} / {}", status.hostname, status.username)),
        ("Hardware Profile", status.profile.clone()),
        ("Kernel Track", status.kernel_track.clone()),
        ("Persistence Tier", status.persistence_preset.clone()),
        (
            "Design Palette",
            format!("{} ({} · {})", active_theme.name, active_theme.mode, active_theme.contrast),
        ),
        ("Flake Directory", cfg.flake_dir.value.display().to_string()),
    ];
    for (k, v) in meta_rows {
        let r = box_new(false, 10);
        let kl = muted_single_line(k);
        unsafe { gtk_widget_set_size_request(kl, 128, -1) };
        let vl = label_single_line(&v);
        add_css(vl, "strata-mono");
        unsafe { gtk_label_set_ellipsize(vl, PANGO_ELLIPSIZE_END) };
        set_expand(vl, true, false);
        box_append(r, kl);
        box_append(r, vl);
        box_append(insp, r);
    }
    box_append(right_col, insp);

    let nav_panel = panel_box(10);
    box_append(
        nav_panel,
        section_header_row("Direct Workflows", Some("Jump to common operations"), None),
    );
    let wf_grid = flow_box_new(8, 8);
    let b_pkg = tonal_button_new("Packages");
    let c1 = ctx.clone();
    connect_clicked(b_pkg, move || switch_to_page(&c1, "packages"));
    let b_per = tonal_button_new("Persistence");
    let c2 = ctx.clone();
    connect_clicked(b_per, move || switch_to_page(&c2, "persistence"));
    let b_thm = tonal_button_new("Themes");
    let c3 = ctx.clone();
    connect_clicked(b_thm, move || switch_to_page(&c3, "themes"));
    let b_ins = button_new("Installer");
    let c4 = ctx.clone();
    connect_clicked(b_ins, move || switch_to_page(&c4, "installer"));
    flow_box_append(wf_grid, b_pkg);
    flow_box_append(wf_grid, b_per);
    flow_box_append(wf_grid, b_thm);
    flow_box_append(wf_grid, b_ins);
    box_append(nav_panel, wf_grid);
    box_append(right_col, nav_panel);

    box_append(container, two_col_split(ctx, left_col, right_col, 16, 780));
}

// ── 2. System Lifecycle ─────────────────────────────────────────────────────

pub(super) fn build_page_lifecycle(stack: Widget, ctx: &UiContext) {
    let (sw, inner) = page_shell(
        ctx,
        "System Lifecycle",
        "Safe single-build closure preview & activation, atomic generation rollback, flake.lock updates, and Nix store GC.",
        None,
    );

    // Top Action Bar: Build & Activate Generation
    let build_panel = panel_box(10);
    let build_btns = box_new(false, 8);
    let preview_btn = primary_button_new("Build & Preview Closure Diff");
    let direct_btn = tonal_button_new("Direct Rebuild");
    box_append(build_btns, direct_btn);
    box_append(build_btns, preview_btn);
    box_append(
        build_panel,
        section_header_row(
            "Build & Activate NixOS Generation",
            Some("Preview builds the closure first and shows exact package diffs before switching."),
            Some(build_btns),
        ),
    );
    let boot_chk = check_new(
        "Stage for next boot only (--boot) instead of live switching current session",
        false,
    );
    box_append(build_panel, boot_chk);
    box_append(inner, build_panel);

    // 2-Column Workbench: Generations Timeline (Left) | Flake Inputs + Store GC (Right)
    let gen_panel = panel_box(10);
    let rb_prev_btn = danger_button_new("Rollback Previous");
    box_append(
        gen_panel,
        section_header_row(
            "System Generations",
            Some("Immutable NixOS generations under /nix/var/nix/profiles"),
            Some(rb_prev_btn),
        ),
    );
    let gens_box = box_new(true, 6);
    box_append(gen_panel, gens_box);

    let right_col = box_new(true, 14);

    // Flake Inputs Panel
    let flake_panel = panel_box(10);
    let f_upd_btn = primary_button_new("Update Inputs");
    box_append(
        flake_panel,
        section_header_row(
            "Flake Lockfile (flake.lock)",
            Some("Pinned nixpkgs & disko revisions"),
            Some(f_upd_btn),
        ),
    );
    let f_opts = box_new(false, 14);
    let commit_chk = check_new("Commit flake.lock to Git", false);
    let rebuild_chk = check_new("Rebuild after update", false);
    box_append(f_opts, commit_chk);
    box_append(f_opts, rebuild_chk);
    box_append(flake_panel, f_opts);
    let flake_box = box_new(true, 6);
    box_append(flake_panel, flake_box);
    box_append(right_col, flake_panel);

    // Store Garbage Collection Panel
    let gc_panel = panel_box(10);
    box_append(
        gc_panel,
        section_header_row(
            "Store Garbage Collection",
            Some("Prune old generations & reclaim store space (active generation is always protected)."),
            None,
        ),
    );
    let gc_row = box_new(false, 8);
    let mode_dd = dropdown_new(&["Keep Latest N Generations", "Keep Since Duration"], 0);
    let keep_spin = spin_new(1.0, 200.0, 1.0, 5.0);
    let since_entry = entry_new("Duration (e.g. 14d)", "14d");
    set_visible(since_entry, false);
    box_append(gc_row, mode_dd);
    box_append(gc_row, keep_spin);
    box_append(gc_row, since_entry);
    box_append(gc_panel, gc_row);

    let gc_row2 = box_new(false, 10);
    let opt_chk = check_new("Optimise store (hardlink deduplicate)", false);
    set_expand(opt_chk, true, false);
    let clean_btn = danger_button_new("Prune & Collect");
    box_append(gc_row2, opt_chk);
    box_append(gc_row2, clean_btn);
    box_append(gc_panel, gc_row2);
    box_append(right_col, gc_panel);

    box_append(inner, two_col_split(ctx, gen_panel, right_col, 16, 780));

    {
        let mut st = ctx.state.borrow_mut();
        st.lifecycle.boot_chk = boot_chk;
        st.lifecycle.commit_chk = commit_chk;
        st.lifecycle.rebuild_chk = rebuild_chk;
        st.lifecycle.flake_box = flake_box;
        st.lifecycle.gens_box = gens_box;
        st.lifecycle.clean_mode_dd = mode_dd;
        st.lifecycle.clean_keep_spin = keep_spin;
        st.lifecycle.clean_since_entry = since_entry;
        st.lifecycle.clean_opt_chk = opt_chk;
    }

    connect_dropdown_selected(mode_dd, move |idx| {
        set_visible(keep_spin, idx == 0);
        set_visible(since_entry, idx == 1);
    });

    let ctx_p = ctx.clone();
    connect_clicked(preview_btn, move || {
        let (cfg, boot_only) = {
            let st = ctx_p.state.borrow();
            (st.cfg.clone(), check_get(st.lifecycle.boot_chk))
        };
        spawn_background_task(
            &ctx_p,
            "Building system closure for diff preview...",
            move |tx| {
                let res = build_and_preview_closure(&cfg, boot_only, &mut |ev| {
                    let _ = tx.send(WorkerMsg::Progress(ev));
                });
                match res {
                    Ok(prev) => {
                        let _ = tx.send(WorkerMsg::PreviewReady(prev));
                    }
                    Err(e) => {
                        let _ = tx.send(WorkerMsg::Finished { ok: false, summary: e });
                    }
                }
            },
        );
    });

    let ctx_d = ctx.clone();
    connect_clicked(direct_btn, move || {
        let (cfg, boot_only, win) = {
            let st = ctx_d.state.borrow();
            (st.cfg.clone(), check_get(st.lifecycle.boot_chk), st.window)
        };
        let ctx_go = ctx_d.clone();
        show_confirm_modal(
            win,
            "Confirm System Rebuild",
            &format!(
                "Run nixos-rebuild {} directly against {}?",
                if boot_only { "boot" } else { "switch" },
                cfg.flake_dir.value.display()
            ),
            None,
            "Rebuild Now",
            false,
            move || {
                let c = cfg.clone();
                spawn_background_task(&ctx_go, "Running nixos-rebuild...", move |tx| {
                    let res = rebuild_direct(&c, boot_only, &mut |ev| {
                        let _ = tx.send(WorkerMsg::Progress(ev));
                    });
                    let _ = tx.send(match res {
                        Ok(msg) => WorkerMsg::Finished { ok: true, summary: msg },
                        Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                    });
                });
            },
            || {},
        );
    });

    let ctx_u = ctx.clone();
    connect_clicked(f_upd_btn, move || {
        let (cfg, do_commit, do_rebuild) = {
            let st = ctx_u.state.borrow();
            (
                st.cfg.clone(),
                check_get(st.lifecycle.commit_chk),
                check_get(st.lifecycle.rebuild_chk),
            )
        };
        spawn_background_task(&ctx_u, "Updating flake.lock inputs...", move |tx| {
            let res = update_flake_lock(&cfg, do_commit, do_rebuild, &mut |ev| {
                let _ = tx.send(WorkerMsg::Progress(ev));
            });
            let _ = tx.send(match res {
                Ok(rep) => WorkerMsg::Finished { ok: true, summary: rep.summary },
                Err(e) => WorkerMsg::Finished { ok: false, summary: e },
            });
        });
    });

    let ctx_rb = ctx.clone();
    connect_clicked(rb_prev_btn, move || {
        let (cfg, win) = {
            let st = ctx_rb.state.borrow();
            (st.cfg.clone(), st.window)
        };
        let ctx_go = ctx_rb.clone();
        show_confirm_modal(
            win,
            "Confirm System Rollback",
            "Roll back to the previous NixOS system generation and switch immediately?",
            None,
            "Rollback Now",
            true,
            move || {
                let c = cfg.clone();
                spawn_background_task(&ctx_go, "Rolling back system generation...", move |tx| {
                    let res = rollback_generation(&c, None, &mut |ev| {
                        let _ = tx.send(WorkerMsg::Progress(ev));
                    });
                    let _ = tx.send(match res {
                        Ok(msg) => WorkerMsg::Finished { ok: true, summary: msg },
                        Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                    });
                });
            },
            || {},
        );
    });

    let ctx_gc = ctx.clone();
    connect_clicked(clean_btn, move || {
        let (cfg, win, mode, keep_n, since_s, opt) = {
            let st = ctx_gc.state.borrow();
            (
                st.cfg.clone(),
                st.window,
                dropdown_selected(st.lifecycle.clean_mode_dd),
                spin_get_int(st.lifecycle.clean_keep_spin).max(1) as usize,
                get_editable_text(st.lifecycle.clean_since_entry),
                check_get(st.lifecycle.clean_opt_chk),
            )
        };
        let retention = if mode == 0 {
            CleanRetention::KeepCount(keep_n)
        } else {
            CleanRetention::KeepSince(since_s)
        };
        let summary = match &retention {
            CleanRetention::KeepCount(n) => format!(
                "Delete old generations beyond the newest {} (current generation preserved) and collect Nix store garbage?",
                n
            ),
            CleanRetention::KeepSince(d) => format!(
                "Delete generations older than '{}' (current generation preserved) and collect Nix store garbage?",
                d
            ),
        };
        let ctx_go = ctx_gc.clone();
        show_confirm_modal(
            win,
            "Confirm Store Garbage Collection",
            &summary,
            None,
            "Prune & Collect",
            true,
            move || {
                let c = cfg.clone();
                let r = retention.clone();
                spawn_background_task(&ctx_go, "Pruning generations & Nix store...", move |tx| {
                    let res = clean_system(&c, r, opt, &mut |ev| {
                        let _ = tx.send(WorkerMsg::Progress(ev));
                    });
                    let _ = tx.send(match res {
                        Ok(msg) => WorkerMsg::Finished { ok: true, summary: msg },
                        Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                    });
                });
            },
            || {},
        );
    });

    add_stack_page(stack, sw, "lifecycle", "Lifecycle");
}

pub(super) fn refresh_lifecycle(ctx: &UiContext) {
    let (cfg, flake_box, gens_box, win) = {
        let st = ctx.state.borrow();
        (st.cfg.clone(), st.lifecycle.flake_box, st.lifecycle.gens_box, st.window)
    };
    clear_box(flake_box);
    match check_flake_inputs(&cfg) {
        Ok(inputs) if !inputs.is_empty() => {
            for inp in inputs {
                let row = list_row_box();
                let name = label_markup_single_line(&format!("<b>{}</b>", escape_markup(&inp.name)));
                unsafe { gtk_widget_set_size_request(name, 110, -1) };
                let rev = code_pill_label(&inp.short_rev);
                let spacer = box_new(false, 0);
                set_expand(spacer, true, false);
                let age = muted_single_line(&format!("{}d ago", inp.age_days));
                box_append(row, name);
                box_append(row, rev);
                box_append(row, spacer);
                box_append(row, age);
                box_append(flake_box, row);
            }
        }
        Ok(_) => box_append(
            flake_box,
            empty_state_box(
                "system-software-update-symbolic",
                "No Flake Inputs",
                "No locked inputs discovered in flake.lock.",
            ),
        ),
        Err(e) => box_append(flake_box, muted_label(&e)),
    }

    clear_box(gens_box);
    let gens = list_generations();
    if gens.is_empty() {
        box_append(
            gens_box,
            empty_state_box(
                "document-open-recent-symbolic",
                "No System Generations",
                "No NixOS profile links found under /nix/var/nix/profiles.",
            ),
        );
    } else {
        for g in gens.into_iter().rev() {
            let row = list_row_box();
            let num_lbl = label_markup_single_line(&format!("<b>Gen {}</b>", g.generation));
            unsafe { gtk_widget_set_size_request(num_lbl, 86, -1) };
            let path_lbl = muted_single_line(&g.store_path);
            add_css(path_lbl, "strata-mono");
            unsafe { gtk_label_set_ellipsize(path_lbl, PANGO_ELLIPSIZE_END) };
            set_expand(path_lbl, true, false);
            box_append(row, num_lbl);
            box_append(row, path_lbl);
            if g.current {
                box_append(row, badge_label("ACTIVE", "ok"));
            } else {
                let act_btn = tonal_button_new("Activate");
                let gen_id = g.generation;
                let c = cfg.clone();
                let ctx_g = ctx.clone();
                connect_clicked(act_btn, move || {
                    let c2 = c.clone();
                    let ctx2 = ctx_g.clone();
                    show_confirm_modal(
                        win,
                        "Activate System Generation",
                        &format!("Switch running system to generation {}?", gen_id),
                        None,
                        "Activate",
                        true,
                        move || {
                            let c3 = c2.clone();
                            spawn_background_task(
                                &ctx2,
                                &format!("Switching to generation {}...", gen_id),
                                move |tx| {
                                    let res = rollback_generation(&c3, Some(gen_id), &mut |ev| {
                                        let _ = tx.send(WorkerMsg::Progress(ev));
                                    });
                                    let _ = tx.send(match res {
                                        Ok(msg) => WorkerMsg::Finished { ok: true, summary: msg },
                                        Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                                    });
                                },
                            );
                        },
                        || {},
                    );
                });
                box_append(row, act_btn);
            }
            box_append(gens_box, row);
        }
    }
}

// ── 3. Diagnostics & Stateless Drift Auditor ────────────────────────────────

pub(super) fn build_page_diagnostics(stack: Widget, ctx: &UiContext) {
    let toolbar = box_new(false, 8);
    let run_doc_btn = primary_button_new("Health Check");
    let run_aud_btn = tonal_button_new("Strict Audit");
    let fix_btn = danger_button_new("Auto-Remediate Drift");
    box_append(toolbar, run_doc_btn);
    box_append(toolbar, run_aud_btn);
    box_append(toolbar, fix_btn);

    let (sw, inner) = page_shell(
        ctx,
        "Diagnostics & Drift Auditor",
        "Non-blocking checks across mount topology, 0600 secrets, sched_ext, THP, PSI OOM, hardware drift, and ephemeral $HOME folders.",
        Some(toolbar),
    );

    let sum_box = box_new(false, 12);
    responsive_row(ctx, sum_box, 680, true);
    box_append(inner, sum_box);

    // Filterable Subsystem Health Checks Panel
    let checks_panel = panel_box(10);
    let filter_bar = flow_box_new(6, 6);
    let mut filter_btns = Vec::new();
    for (fid, flbl) in [("all", "All"), ("issues", "Warnings & Failures"), ("ok", "Passed")] {
        let fb = chip_button_new(flbl);
        if fid == "all" {
            add_css(fb, "strata-chip-active");
        }
        let ctx_f = ctx.clone();
        let target = fid.to_string();
        connect_clicked(fb, move || {
            let rep_opt = {
                let mut st = ctx_f.state.borrow_mut();
                st.diag.filter = target.clone();
                for (id, btn) in &st.diag.filter_btns {
                    if *id == target {
                        add_css(*btn, "strata-chip-active");
                    } else {
                        remove_css(*btn, "strata-chip-active");
                    }
                }
                st.diag.last_report.clone()
            };
            if let Some(rep) = rep_opt {
                render_diagnostics_report(&ctx_f, &rep);
            }
        });
        flow_box_append(filter_bar, fb);
        filter_btns.push((fid.to_string(), fb));
    }
    box_append(
        checks_panel,
        section_header_row(
            "Subsystem Health Checks",
            Some("Kernel, security, storage, and stateless runtime assertions"),
            Some(filter_bar),
        ),
    );
    let checks_box = box_new(true, 6);
    box_append(checks_panel, checks_box);
    box_append(inner, checks_panel);

    // 2-Column Lower Split: Ephemeral $HOME Drift | Recommendations
    let drift_panel = panel_box(10);
    box_append(
        drift_panel,
        section_header_row(
            "Ephemeral $HOME Drift",
            Some("Top-level ~/ directories and files not yet declared in /persist (reset on reboot)"),
            None,
        ),
    );
    let drift_box = box_new(true, 6);
    box_append(drift_panel, drift_box);

    let sugg_panel = panel_box(10);
    box_append(
        sugg_panel,
        section_header_row(
            "Recommended Actions",
            Some("Prioritized guidance from latest audit"),
            None,
        ),
    );
    let sugg_box = box_new(true, 6);
    box_append(sugg_panel, sugg_box);

    box_append(inner, two_col_split(ctx, drift_panel, sugg_panel, 16, 780));

    {
        let mut st = ctx.state.borrow_mut();
        st.diag.summary_box = sum_box;
        st.diag.checks_box = checks_box;
        st.diag.drift_box = drift_box;
        st.diag.suggestions_box = sugg_box;
        st.diag.filter_btns = filter_btns;
    }

    let ctx_1 = ctx.clone();
    connect_clicked(run_doc_btn, move || {
        trigger_async_diagnostics(&ctx_1, false, false, false, Some("Health check complete."));
    });

    let ctx_2 = ctx.clone();
    connect_clicked(run_aud_btn, move || {
        trigger_async_diagnostics(&ctx_2, true, true, false, None);
    });

    let ctx_3 = ctx.clone();
    connect_clicked(fix_btn, move || {
        let win = ctx_3.state.borrow().window;
        let ctx_go = ctx_3.clone();
        show_confirm_modal(
            win,
            "Auto-Remediate Safe Drift",
            "Automatically repair safe drift (e.g. persist unpersisted folders & fix secret permissions)?",
            None,
            "Run Auto-Remediation",
            false,
            move || {
                trigger_async_diagnostics(&ctx_go, true, false, true, None);
            },
            || {},
        );
    });

    add_stack_page(stack, sw, "diagnostics", "Diagnostics");
}

pub(super) fn render_diagnostics_report(ctx: &UiContext, rep: &DiagnosticsReport) {
    let (cfg, sum_box, checks_box, drift_box, sugg_box, filter) = {
        let st = ctx.state.borrow();
        (
            st.cfg.clone(),
            st.diag.summary_box,
            st.diag.checks_box,
            st.diag.drift_box,
            st.diag.suggestions_box,
            st.diag.filter.clone(),
        )
    };

    clear_box(sum_box);
    box_append(
        sum_box,
        stat_tile("PASSED", &rep.ok_count.to_string(), "Subsystems verified", Some("ok")),
    );
    box_append(
        sum_box,
        stat_tile(
            "WARNINGS",
            &rep.warn_count.to_string(),
            "Advisory drift or optional items",
            if rep.warn_count > 0 { Some("warn") } else { None },
        ),
    );
    box_append(
        sum_box,
        stat_tile(
            "FAILURES",
            &rep.fail_count.to_string(),
            if rep.fail_count == 0 { "No blocking issues" } else { "Requires remediation" },
            if rep.fail_count > 0 { Some("fail") } else { Some("ok") },
        ),
    );

    clear_box(checks_box);
    let mut shown = 0usize;
    for c in &rep.checks {
        let keep = match filter.as_str() {
            "issues" => c.status != "ok",
            "ok" => c.status == "ok",
            _ => true,
        };
        if !keep {
            continue;
        }
        shown += 1;
        let row = list_row_box();
        let b = badge_label(&c.status.to_ascii_uppercase(), c.status);
        let cat = code_pill_label(c.category);
        let name = label_markup_wrap(&format!("<b>{}</b>", escape_markup(&c.name)));
        unsafe { gtk_widget_set_size_request(name, 140, -1) };
        let det = muted_label(&c.detail);
        unsafe { gtk_label_set_wrap(det, 1) };
        set_expand(det, true, false);
        box_append(row, b);
        box_append(row, cat);
        box_append(row, name);
        box_append(row, det);
        box_append(checks_box, row);
    }
    if shown == 0 {
        box_append(
            checks_box,
            empty_state_box(
                "emblem-ok-symbolic",
                "No Checks Match Filter",
                "Select 'All' above to view all subsystem check results.",
            ),
        );
    }

    clear_box(drift_box);
    if rep.unpersisted_home.is_empty() {
        box_append(
            drift_box,
            empty_state_box(
                "emblem-ok-symbolic",
                "Zero Ephemeral Home Drift",
                "All top-level $HOME directories and files are covered by declarative persistence.",
            ),
        );
    } else {
        for item in &rep.unpersisted_home {
            let row = list_row_box();
            let lbl = code_pill_label(&format!("~/{}", item.name));
            let tag = badge_label(
                if item.is_dir {
                    "EPHEMERAL DIR"
                } else {
                    "EPHEMERAL FILE"
                },
                "warn",
            );
            let spacer = box_new(false, 0);
            set_expand(spacer, true, false);
            let btn = tonal_button_new("Persist");
            let c = cfg.clone();
            let f_name = item.name.clone();
            let kind = if item.is_dir {
                PersistKind::Directory
            } else {
                PersistKind::File
            };
            let ctx_p = ctx.clone();
            connect_clicked(btn, move || {
                let c2 = c.clone();
                let f2 = f_name.clone();
                run_async_save(&ctx_p, None, move || {
                    add_persist_path(&c2, PersistScope::User, kind, &f2)
                });
            });
            box_append(row, lbl);
            box_append(row, tag);
            box_append(row, spacer);
            box_append(row, btn);
            box_append(drift_box, row);
        }
    }

    clear_box(sugg_box);
    if rep.suggestions.is_empty() {
        box_append(
            sugg_box,
            empty_state_box(
                "emblem-default-symbolic",
                "System Aligned",
                "No recommended remediation actions.",
            ),
        );
    } else {
        for s in &rep.suggestions {
            let row = list_row_box();
            box_append(row, icon_sized("dialog-information-symbolic", 15));
            let lbl = label_new(s);
            unsafe { gtk_label_set_wrap(lbl, 1) };
            set_expand(lbl, true, false);
            box_append(row, lbl);
            box_append(sugg_box, row);
        }
    }
    let _ = set_status;
}
