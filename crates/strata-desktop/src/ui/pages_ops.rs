//! Storage & Provisioning Workspaces: 10. Btrfs Snapshots, 11. Configuration Studio, 12. System Installer.

use super::{
    add_stack_page, kv_row, page_shell, page_shell_fill, responsive_row, run_async_action,
    run_async_save, section_header_row, set_status, spawn_background_task, trigger_async_preflight,
    two_col_split, InstallerFormWidgets, SetupFormWidgets, UiContext, WorkerMsg,
};
use crate::contract::{
    dns_modes, dns_over_tls_modes, dnssec_modes, kernels, palettes, profiles, recovery_schedules,
    schedulers, virt_types,
};
use crate::gtk_ffi::*;
use crate::installer::{
    execute_install_with_elevation, execute_repair_with_elevation, stage_dry_run_install,
    InstallerWizardState, PreflightReport,
};
use crate::json::JsonValue;
use crate::schema::{validate_manifest, DSCP_MODES};
use crate::snapshot::{
    create_snapshot, list_snapshots, prune_snapshots, restore_snapshot_path, snapshot_dir,
};
use crate::state::{
    apply_setup_spec, extract_setup_spec, get_recovery_policy, import_manifest_from_file,
    load_manifest, load_or_default_manifest, restore_manifest_from_backup, save_raw_manifest_json,
    update_recovery_policy, RecoveryPolicy, SystemSetupSpec,
};
use std::path::PathBuf;

// ── 10. Btrfs Snapshots ─────────────────────────────────────────────────────

pub(super) fn build_page_snapshots(stack: Widget, ctx: &UiContext) {
    let (sw, inner) = page_shell(
        ctx,
        "Btrfs Snapshots",
        "Create read-only CoW checkpoints of /persist, manage retention, and restore individual files or directories.",
        None,
    );

    // Top Action Bar: Create Checkpoint + Retention Prune
    let top_panel = panel_box(10);
    let dir_lbl = code_pill_label("/persist/.snapshots");
    box_append(
        top_panel,
        section_header_row(
            "Checkpoint Management",
            Some("Snapshots run asynchronously with automatic privilege handling"),
            Some(dir_lbl),
        ),
    );

    let c_row = box_new(false, 8);
    let label_entry = entry_new("Snapshot label (e.g. manual, pre-upgrade)", "manual");
    set_expand(label_entry, true, false);
    let create_btn = primary_button_new("Create Snapshot");
    box_append(c_row, label_entry);
    box_append(c_row, create_btn);
    box_append(top_panel, c_row);

    let p_row = box_new(false, 8);
    let keep_spin = spin_new(0.0, 200.0, 1.0, 10.0);
    let prune_btn = danger_button_new("Prune Oldest");
    box_append(p_row, muted_single_line("Retain newest N snapshots:"));
    box_append(p_row, keep_spin);
    let p_spacer = box_new(false, 0);
    set_expand(p_spacer, true, false);
    box_append(p_row, p_spacer);
    box_append(p_row, prune_btn);
    box_append(top_panel, p_row);
    box_append(inner, top_panel);

    // Automated Recovery Schedule & Space Guard Policy
    let rec_panel = panel_box(10);
    let rec_save_btn = primary_button_new("Save Recovery Policy");
    box_append(
        rec_panel,
        section_header_row(
            "Automated Recovery Policy",
            Some("Scheduled systemd timer, snapshot retention, and free-space guard for /persist"),
            Some(rec_save_btn),
        ),
    );
    let rec_enable_sw = switch_new(true);
    let rec_sched_dd = dropdown_new(recovery_schedules(), 1);
    let rec_ret_spin = spin_new(1.0, 90.0, 1.0, 14.0);
    let rec_free_spin = spin_new(5.0, 50.0, 1.0, 10.0);
    let rec_grid = box_new(false, 12);
    let rec_left = box_new(true, 6);
    let rec_right = box_new(true, 6);
    box_append(rec_left, kv_row("Automated Snapshots", rec_enable_sw));
    box_append(rec_left, kv_row("Snapshot Schedule", rec_sched_dd));
    box_append(rec_right, kv_row("Retention (count)", rec_ret_spin));
    box_append(rec_right, kv_row("Min Free Space Guard (%)", rec_free_spin));
    box_append(rec_grid, rec_left);
    box_append(rec_grid, rec_right);
    responsive_row(ctx, rec_grid, 720, true);
    box_append(rec_panel, rec_grid);
    box_append(inner, rec_panel);

    // 2-Column Split: Available Snapshots | CoW Path Restore Inspector
    let list_panel = panel_box(10);
    box_append(
        list_panel,
        section_header_row(
            "Available Checkpoints",
            Some("Select a snapshot to populate the Restore Inspector"),
            None,
        ),
    );
    let list_box = box_new(true, 6);
    box_append(list_panel, list_box);

    let res_panel = panel_box(10);
    box_append(
        res_panel,
        section_header_row(
            "CoW Path Restore Inspector",
            Some("Reflink-copy a file or folder from a read-only snapshot back into /persist"),
            None,
        ),
    );
    let snap_name_e = entry_new("Select a snapshot on the left", "");
    let rel_path_e = entry_new("Relative path (e.g. homes/user/.config)", "");
    box_append(res_panel, kv_row("Source Snapshot", snap_name_e));
    box_append(res_panel, kv_row("Relative Path", rel_path_e));

    let preview_box = inset_box(4);
    box_append(preview_box, eyebrow_label("TARGET DESTINATION PREVIEW"));
    let preview_lbl = muted_label("Select a snapshot and enter a relative path to preview.");
    add_css(preview_lbl, "strata-mono");
    box_append(preview_box, preview_lbl);
    box_append(res_panel, preview_box);

    let restore_btn = danger_button_new("Restore Path into /persist");
    box_append(res_panel, restore_btn);

    box_append(inner, two_col_split(ctx, list_panel, res_panel, 16, 780));

    {
        let mut st = ctx.state.borrow_mut();
        st.snapshots.dir_lbl = dir_lbl;
        st.snapshots.label_entry = label_entry;
        st.snapshots.keep_spin = keep_spin;
        st.snapshots.rec_enable_sw = rec_enable_sw;
        st.snapshots.rec_sched_dd = rec_sched_dd;
        st.snapshots.rec_ret_spin = rec_ret_spin;
        st.snapshots.rec_free_spin = rec_free_spin;
        st.snapshots.restore_entry = snap_name_e;
        st.snapshots.restore_path_entry = rel_path_e;
        st.snapshots.restore_preview_lbl = preview_lbl;
        st.snapshots.list_box = list_box;
    }

    let ctx_rec = ctx.clone();
    connect_clicked(rec_save_btn, move || {
        let (cfg, policy) = {
            let st = ctx_rec.state.borrow();
            let sched_idx = dropdown_selected(st.snapshots.rec_sched_dd);
            let schedule = recovery_schedules()
                .get(sched_idx)
                .copied()
                .unwrap_or("daily")
                .to_string();
            (
                st.cfg.clone(),
                RecoveryPolicy {
                    enable: switch_get(st.snapshots.rec_enable_sw),
                    schedule,
                    retention: spin_get_int(st.snapshots.rec_ret_spin) as i64,
                    min_free_percent: spin_get_int(st.snapshots.rec_free_spin) as i64,
                },
            )
        };
        run_async_save(&ctx_rec, None, move || {
            update_recovery_policy(&cfg, &policy)
        });
    });

    // Live restore destination preview
    let update_preview = {
        let ctx_pv = ctx.clone();
        move || {
            let (cfg, s_name, rel, plbl) = {
                let st = ctx_pv.state.borrow();
                (
                    st.cfg.clone(),
                    get_editable_text(st.snapshots.restore_entry),
                    get_editable_text(st.snapshots.restore_path_entry),
                    st.snapshots.restore_preview_lbl,
                )
            };
            let s_trim = s_name.trim();
            let r_trim = rel.trim().trim_start_matches('/');
            if s_trim.is_empty() || r_trim.is_empty() {
                label_set_text(plbl, "Select a snapshot and enter a relative path to preview.");
            } else {
                label_set_text(
                    plbl,
                    &format!(
                        "{}/{}/{}  ->  {}/{}",
                        snapshot_dir(&cfg).display(),
                        s_trim,
                        r_trim,
                        cfg.persist_root.value.display(),
                        r_trim
                    ),
                );
            }
        }
    };
    let up1 = update_preview.clone();
    connect_changed(snap_name_e, move || up1());
    connect_changed(rel_path_e, move || update_preview());

    let ctx_cr = ctx.clone();
    connect_clicked(create_btn, move || {
        let (cfg, label) = {
            let st = ctx_cr.state.borrow();
            (st.cfg.clone(), get_editable_text(st.snapshots.label_entry))
        };
        run_async_action(
            &ctx_cr,
            "Creating read-only Btrfs snapshot...",
            None,
            true,
            vec![],
            move || create_snapshot(&cfg, &label),
        );
    });

    let ctx_pr = ctx.clone();
    connect_clicked(prune_btn, move || {
        let (cfg, win, keep) = {
            let st = ctx_pr.state.borrow();
            (
                st.cfg.clone(),
                st.window,
                spin_get_int(st.snapshots.keep_spin).max(0) as usize,
            )
        };
        let ctx_go = ctx_pr.clone();
        show_confirm_modal(
            win,
            "Confirm Snapshot Pruning",
            &format!("Delete oldest Btrfs snapshots beyond the newest {}?", keep),
            None,
            "Prune Snapshots",
            true,
            move || {
                let c2 = cfg.clone();
                run_async_action(
                    &ctx_go,
                    "Pruning old Btrfs snapshots...",
                    None,
                    true,
                    vec![],
                    move || prune_snapshots(&c2, keep),
                );
            },
            || {},
        );
    });

    let ctx_rs = ctx.clone();
    connect_clicked(restore_btn, move || {
        let (cfg, win, s_name, rel) = {
            let st = ctx_rs.state.borrow();
            (
                st.cfg.clone(),
                st.window,
                get_editable_text(st.snapshots.restore_entry),
                get_editable_text(st.snapshots.restore_path_entry),
            )
        };
        let clean_rel = rel.trim().trim_start_matches('/').to_string();
        if s_name.trim().is_empty() || clean_rel.is_empty() {
            set_status(
                &ctx_rs,
                false,
                "Select a snapshot and enter a relative path inside /persist before restoring.",
            );
            return;
        }
        let detail = format!(
            "Source:      {}/{}/{}\nDestination: {}/{}\nMethod:      Btrfs CoW reflink copy",
            snapshot_dir(&cfg).display(),
            s_name.trim(),
            clean_rel,
            cfg.persist_root.value.display(),
            clean_rel
        );
        let ctx_go = ctx_rs.clone();
        show_confirm_modal(
            win,
            "Confirm CoW Path Restore",
            &format!("Restore '{}' from snapshot '{}'?", clean_rel, s_name.trim()),
            Some(&detail),
            "Restore Path",
            true,
            move || {
                let c2 = cfg.clone();
                let s2 = s_name.clone();
                let r2 = rel.clone();
                run_async_action(
                    &ctx_go,
                    "Restoring path from Btrfs snapshot...",
                    None,
                    false,
                    vec![],
                    move || restore_snapshot_path(&c2, &s2, &r2),
                );
            },
            || {},
        );
    });

    add_stack_page(stack, sw, "snapshots", "Btrfs Snapshots");
}

pub(super) fn refresh_snapshots(ctx: &UiContext) {
    let (cfg, dir_lbl, list_box, snap_entry, rec_en, rec_sc, rec_ret, rec_free) = {
        let st = ctx.state.borrow();
        (
            st.cfg.clone(),
            st.snapshots.dir_lbl,
            st.snapshots.list_box,
            st.snapshots.restore_entry,
            st.snapshots.rec_enable_sw,
            st.snapshots.rec_sched_dd,
            st.snapshots.rec_ret_spin,
            st.snapshots.rec_free_spin,
        )
    };
    let doc = load_or_default_manifest(&cfg);
    let rec = get_recovery_policy(&doc);
    switch_set(rec_en, rec.enable);
    if let Some(i) = recovery_schedules().iter().position(|&s| s == rec.schedule) {
        dropdown_set_selected(rec_sc, i);
    }
    spin_set_val(rec_ret, rec.retention as f64);
    spin_set_val(rec_free, rec.min_free_percent as f64);
    label_set_text(dir_lbl, &snapshot_dir(&cfg).display().to_string());
    clear_box(list_box);
    let snaps = list_snapshots(&cfg);
    if snaps.is_empty() {
        box_append(
            list_box,
            empty_state_box(
                "drive-harddisk-symbolic",
                "No Btrfs Snapshots Found",
                "Create a read-only checkpoint above before making major system changes.",
            ),
        );
    } else {
        for s in snaps.into_iter().rev() {
            let row = list_row_box();
            let pill = code_pill_label(&s.name);
            let spacer = box_new(false, 0);
            set_expand(spacer, true, false);
            let sel_btn = tonal_button_new("Select");
            let name = s.name;
            connect_clicked(sel_btn, move || {
                set_editable_text(snap_entry, &name);
            });
            box_append(row, pill);
            box_append(row, spacer);
            box_append(row, sel_btn);
            box_append(list_box, row);
        }
    }
}

// ── 11. Configuration Studio (Guided Setup, Raw Manifest, 3-Layer Config) ───

pub(super) fn build_page_settings_config(stack: Widget, ctx: &UiContext) {
    let (page, inner) = page_shell_fill(
        ctx,
        "System Configuration Studio",
        "Structured Schema v2 setup with progressive disclosure, raw manifest.json editor, and runtime environment provenance.",
        None,
    );

    let nb = unsafe { gtk_notebook_new() };
    set_expand(nb, true, true);
    box_append(inner, nb);

    // ── Tab 1: Guided Setup (Progressive Disclosure Sections) ───────────────
    let setup_box = box_new(true, 12);
    set_expand(setup_box, true, false);
    set_all_margins(setup_box, 12);

    let setup_bar = flow_box_new(8, 8);
    let save_setup_btn = primary_button_new("Validate & Save Setup");
    let import_btn = tonal_button_new("Import JSON...");
    let detect_gpu_btn = tonal_button_new("Auto-Detect GPUs & PRIME");
    flow_box_append(setup_bar, save_setup_btn);
    flow_box_append(setup_bar, import_btn);
    flow_box_append(setup_bar, detect_gpu_btn);
    box_append(setup_box, setup_bar);

    // Group 1: Identity & Localization (expanded by default)
    let id_inner = panel_box(8);
    let hostname = entry_new("strata", "");
    let username = entry_new("user", "");
    let timezone = entry_new("UTC", "");
    let locale = entry_new("en_US.UTF-8", "");
    let kb_layout = entry_new("us", "");
    let kb_variant = entry_new("", "");
    let kb_options = entry_new("", "");
    let profile = dropdown_new(profiles(), 0);
    let palette = dropdown_new(palettes(), 0);
    box_append(id_inner, kv_row("Hostname", hostname));
    box_append(id_inner, kv_row("Primary Username", username));
    box_append(id_inner, kv_row("Timezone (IANA)", timezone));
    box_append(id_inner, kv_row("Locale", locale));
    box_append(id_inner, kv_row("Keyboard Layout", kb_layout));
    box_append(id_inner, kv_row("Keyboard Variant", kb_variant));
    box_append(id_inner, kv_row("Keyboard Options", kb_options));
    box_append(id_inner, kv_row("Hardware Profile", profile));
    box_append(id_inner, kv_row("Design Palette", palette));
    box_append(
        setup_box,
        disclosure_box("Identity, Localization & Role", true, id_inner),
    );

    // Group 2: Storage, Zram & Kernel (progressive disclosure)
    let sto_inner = panel_box(8);
    let disk = entry_new("/dev/nvme0n1", "");
    let encryption = switch_new(false);
    let smartd = switch_new(false);
    let tpm2_unlock = switch_new(false);
    let tmpfs_root = entry_new("25%", "");
    let tmpfs_tmp = entry_new("25%", "");
    let zram_pct = spin_new(10.0, 200.0, 5.0, 100.0);
    let zram_max = spin_new(1.0, 128.0, 1.0, 8.0);
    let kernel = dropdown_new(kernels(), 0);
    let virt = dropdown_new(virt_types(), 0);
    let fwupd = switch_new(true);
    let thunderbolt = switch_new(false);
    let sensors = switch_new(false);
    let battery_limit = spin_new(0.0, 100.0, 5.0, 0.0);
    set_tooltip(
        battery_limit,
        "Set to 0 to disable charge threshold, or 40-100 to cap laptop battery charge %.",
    );
    box_append(sto_inner, kv_row("Storage Disk (/dev/...)", disk));
    box_append(sto_inner, kv_row("LUKS2 Encryption", encryption));
    box_append(sto_inner, kv_row("S.M.A.R.T. Health Monitor", smartd));
    box_append(sto_inner, kv_row("TPM 2.0 LUKS2 Unlock", tpm2_unlock));
    box_append(sto_inner, kv_row("tmpfs / Size", tmpfs_root));
    box_append(sto_inner, kv_row("tmpfs /tmp Size", tmpfs_tmp));
    box_append(sto_inner, kv_row("Zram % of RAM", zram_pct));
    box_append(sto_inner, kv_row("Zram Max (GiB)", zram_max));
    box_append(sto_inner, kv_row("Kernel Track", kernel));
    box_append(sto_inner, kv_row("Virtualization Guest", virt));
    box_append(sto_inner, kv_row("fwupd Firmware Updates", fwupd));
    box_append(sto_inner, kv_row("Thunderbolt / USB4 (bolt)", thunderbolt));
    box_append(sto_inner, kv_row("IIO Ambient/Motion Sensors", sensors));
    box_append(sto_inner, kv_row("Battery Charge Limit (0=off)", battery_limit));
    box_append(
        setup_box,
        disclosure_box("Storage, Hardware, Zram & Kernel", false, sto_inner),
    );

    // Group 3: GPU & Hybrid PRIME (progressive disclosure)
    let gpu_inner = panel_box(8);
    let nvidia_open = switch_new(true);
    let gpu_row = box_new(false, 12);
    let gpu_intel = check_new("intel", false);
    let gpu_amd = check_new("amd", false);
    let gpu_nvidia = check_new("nvidia", false);
    box_append(gpu_row, gpu_intel);
    box_append(gpu_row, gpu_amd);
    box_append(gpu_row, gpu_nvidia);
    let prime_intel = entry_new("PCI:0:2:0 (optional)", "");
    let prime_amd = entry_new("PCI:5:0:0 (optional)", "");
    let prime_nvidia = entry_new("PCI:1:0:0 (optional)", "");
    box_append(gpu_inner, kv_row("GPU Vendors", gpu_row));
    box_append(gpu_inner, kv_row("NVIDIA Open Modules", nvidia_open));
    box_append(gpu_inner, kv_row("PRIME intelBusId", prime_intel));
    box_append(gpu_inner, kv_row("PRIME amdgpuBusId", prime_amd));
    box_append(gpu_inner, kv_row("PRIME nvidiaBusId", prime_nvidia));
    box_append(
        setup_box,
        disclosure_box("Graphics & Hybrid PRIME Bus IDs", false, gpu_inner),
    );

    // Group 4: Network, CAKE SQM, DSCP QoS & Performance (progressive disclosure)
    let net_inner = panel_box(8);
    let dns = dropdown_new(dns_modes(), 0);
    let dns_dot = dropdown_new(dns_over_tls_modes(), 1);
    let dnssec = dropdown_new(dnssec_modes(), 1);
    let mdns = switch_new(false);
    let mac_rand = switch_new(false);
    let tailscale = switch_new(false);
    let tcp_bbr = switch_new(true);
    let mtu_probe = switch_new(true);
    let sqm_en = switch_new(false);
    let sqm_up = spin_new(1.0, 10000.0, 5.0, 50.0);
    let sqm_down = spin_new(0.0, 10000.0, 10.0, 0.0);
    let sqm_rtt = entry_new("50ms", "50ms");
    let qos_en = switch_new(true);
    let qos_dscp = dropdown_new(DSCP_MODES, 0);
    let qos_prio = spin_new(0.0, 7.0, 1.0, 6.0);
    let qos_ports = entry_new("27015-27050, 3478, 4379-4380", "");
    let perf_tuning = switch_new(true);
    let perf_sched = dropdown_new(schedulers(), 0);
    let shader_max = spin_new(1.0, 64.0, 1.0, 4.0);
    let nix_daemon_iso = switch_new(true);
    let gamemode = switch_new(false);
    let thermald = switch_new(false);
    let irqbalance = switch_new(false);
    let oomd_limit = spin_new(50.0, 95.0, 5.0, 80.0);
    box_append(net_inner, kv_row("DNS Privacy Mode", dns));
    box_append(net_inner, kv_row("DNS-over-TLS (resolved)", dns_dot));
    box_append(net_inner, kv_row("DNSSEC Policy", dnssec));
    box_append(net_inner, kv_row("mDNS / Avahi Discovery", mdns));
    box_append(net_inner, kv_row("Wi-Fi MAC Randomization", mac_rand));
    box_append(net_inner, kv_row("Tailscale Mesh VPN", tailscale));
    box_append(net_inner, kv_row("TCP BBR Congestion Ctrl", tcp_bbr));
    box_append(net_inner, kv_row("TCP MTU Probing", mtu_probe));
    box_append(net_inner, kv_row("CAKE SQM Enable", sqm_en));
    box_append(net_inner, kv_row("SQM Upload (Mbit/s)", sqm_up));
    box_append(net_inner, kv_row("SQM Download (Mbit/s)", sqm_down));
    box_append(net_inner, kv_row("SQM Target RTT", sqm_rtt));
    box_append(net_inner, kv_row("Interactive UDP QoS", qos_en));
    box_append(net_inner, kv_row("QoS DSCP Class", qos_dscp));
    box_append(net_inner, kv_row("QoS WMM Priority (0-7)", qos_prio));
    box_append(net_inner, kv_row("QoS UDP Ports", qos_ports));
    box_append(net_inner, kv_row("Performance Tuning", perf_tuning));
    box_append(net_inner, kv_row("sched_ext Scheduler", perf_sched));
    box_append(net_inner, kv_row("Shader Cache Max (GiB)", shader_max));
    box_append(net_inner, kv_row("Nix Daemon Isolation", nix_daemon_iso));
    box_append(net_inner, kv_row("Feral GameMode", gamemode));
    box_append(net_inner, kv_row("Intel Thermald", thermald));
    box_append(net_inner, kv_row("IRQ Balance", irqbalance));
    box_append(net_inner, kv_row("OOMD PSI Limit (%)", oomd_limit));
    box_append(
        setup_box,
        disclosure_box("Network, CAKE SQM, DSCP QoS & Scheduler", false, net_inner),
    );

    let setup_sw = scrolled_page_new(setup_box);
    set_expand(setup_sw, true, true);
    unsafe { gtk_notebook_append_page(nb, setup_sw, label_single_line("Guided Setup")) };

    // ── Tab 2: Raw manifest.json Studio ─────────────────────────────────────
    let raw_box = box_new(true, 10);
    set_expand(raw_box, true, true);
    set_all_margins(raw_box, 12);
    let raw_btns = flow_box_new(8, 8);
    let raw_reload = tonal_button_new("Reload");
    let raw_fmt = tonal_button_new("Validate & Format");
    let raw_save = primary_button_new("Save Atomically");
    let raw_restore = danger_button_new("Restore .bak");
    flow_box_append(raw_btns, raw_reload);
    flow_box_append(raw_btns, raw_fmt);
    flow_box_append(raw_btns, raw_save);
    flow_box_append(raw_btns, raw_restore);
    box_append(raw_box, raw_btns);
    let raw_tv = text_view_new(true, true);
    add_css(raw_tv, "strata-log-view");
    let raw_sw = scrolled_new(raw_tv);
    set_expand(raw_sw, true, true);
    box_append(raw_box, raw_sw);
    unsafe { gtk_notebook_append_page(nb, raw_box, label_single_line("Raw manifest.json")) };

    // ── Tab 3: Runtime Environment & Paths ──────────────────────────────────
    let cfg_box = box_new(true, 12);
    set_expand(cfg_box, true, false);
    set_all_margins(cfg_box, 12);
    let cfg_rows_panel = panel_box(8);
    box_append(
        cfg_rows_panel,
        section_header_row(
            "Effective Runtime Paths & Environment",
            Some("Precedence: Session Override > STRATA_* Environment > Auto-Discovered Default"),
            None,
        ),
    );
    let cfg_rows_box = box_new(true, 6);
    box_append(cfg_rows_panel, cfg_rows_box);
    box_append(cfg_box, cfg_rows_panel);

    let cfg_sw = scrolled_page_new(cfg_box);
    set_expand(cfg_sw, true, true);
    unsafe { gtk_notebook_append_page(nb, cfg_sw, label_single_line("Runtime Env")) };

    {
        let mut st = ctx.state.borrow_mut();
        st.settings.setup = Some(SetupFormWidgets {
            hostname,
            username,
            timezone,
            locale,
            kb_layout,
            kb_variant,
            kb_options,
            profile,
            palette,
            disk,
            encryption,
            smartd,
            tpm2_unlock,
            tmpfs_root,
            tmpfs_tmp,
            zram_pct,
            zram_max,
            kernel,
            virt,
            fwupd,
            thunderbolt,
            sensors,
            battery_limit,
            nvidia_open,
            gpu_intel,
            gpu_amd,
            gpu_nvidia,
            prime_intel,
            prime_amd,
            prime_nvidia,
            dns,
            dns_dot,
            dnssec,
            mdns,
            mac_rand,
            tailscale,
            tcp_bbr,
            mtu_probe,
            sqm_en,
            sqm_up,
            sqm_down,
            sqm_rtt,
            qos_en,
            qos_dscp,
            qos_prio,
            qos_ports,
            perf_tuning,
            perf_sched,
            shader_max,
            nix_daemon_iso,
            gamemode,
            thermald,
            irqbalance,
            oomd_limit,
        });
        st.settings.raw_tv = raw_tv;
        st.settings.cfg_rows_box = cfg_rows_box;
    }

    // Wire Guided Setup handlers
    let ctx_ss = ctx.clone();
    connect_clicked(save_setup_btn, move || {
        let (cfg, spec) = {
            let st = ctx_ss.state.borrow();
            let s = st.settings.setup.as_ref().unwrap();
            let mut gpus = Vec::new();
            if check_get(s.gpu_intel) {
                gpus.push("intel".into());
            }
            if check_get(s.gpu_amd) {
                gpus.push("amd".into());
            }
            if check_get(s.gpu_nvidia) {
                gpus.push("nvidia".into());
            }
            let opt_e = |w: Widget| -> Option<String> {
                let t = get_editable_text(w).trim().to_string();
                if t.is_empty() { None } else { Some(t) }
            };
            let ports: Vec<String> = get_editable_text(s.qos_ports)
                .split(|c: char| c == ',' || c.is_whitespace())
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect();
            (
                st.cfg.clone(),
                SystemSetupSpec {
                    hostname: get_editable_text(s.hostname),
                    username: get_editable_text(s.username),
                    timezone: get_editable_text(s.timezone),
                    locale: get_editable_text(s.locale),
                    keyboard_layout: get_editable_text(s.kb_layout),
                    keyboard_variant: get_editable_text(s.kb_variant),
                    keyboard_options: get_editable_text(s.kb_options),
                    profile: profiles().get(dropdown_selected(s.profile)).copied().unwrap_or("desktop").to_string(),
                    palette: palettes().get(dropdown_selected(s.palette)).copied().unwrap_or("obsidian-cyan").to_string(),
                    disk: get_editable_text(s.disk),
                    encryption: switch_get(s.encryption),
                    smartd: switch_get(s.smartd),
                    tpm2_unlock: switch_get(s.tpm2_unlock),
                    tmpfs_root_size: get_editable_text(s.tmpfs_root),
                    tmpfs_tmp_size: get_editable_text(s.tmpfs_tmp),
                    zram_percent: spin_get_int(s.zram_pct) as i64,
                    zram_max_gib: spin_get_int(s.zram_max) as i64,
                    kernel: kernels().get(dropdown_selected(s.kernel)).copied().unwrap_or("latest").to_string(),
                    virtualization: virt_types().get(dropdown_selected(s.virt)).copied().unwrap_or("none").to_string(),
                    fwupd: switch_get(s.fwupd),
                    thunderbolt: switch_get(s.thunderbolt),
                    sensors: switch_get(s.sensors),
                    battery_charge_limit: {
                        let v = spin_get_int(s.battery_limit) as i64;
                        (v > 0).then_some(v)
                    },
                    nvidia_open: switch_get(s.nvidia_open),
                    gpus,
                    prime_intel: opt_e(s.prime_intel),
                    prime_amd: opt_e(s.prime_amd),
                    prime_nvidia: opt_e(s.prime_nvidia),
                    dns: dns_modes().get(dropdown_selected(s.dns)).copied().unwrap_or("system").to_string(),
                    dns_over_tls: dns_over_tls_modes().get(dropdown_selected(s.dns_dot)).copied().unwrap_or("opportunistic").to_string(),
                    dnssec: dnssec_modes().get(dropdown_selected(s.dnssec)).copied().unwrap_or("allow-downgrade").to_string(),
                    mdns: switch_get(s.mdns),
                    mac_randomization: switch_get(s.mac_rand),
                    tailscale: switch_get(s.tailscale),
                    tcp_bbr: switch_get(s.tcp_bbr),
                    tcp_mtu_probing: switch_get(s.mtu_probe),
                    sqm_enable: switch_get(s.sqm_en),
                    sqm_upload_mbit: spin_get_int(s.sqm_up) as i64,
                    sqm_download_mbit: spin_get_int(s.sqm_down) as i64,
                    sqm_rtt: get_editable_text(s.sqm_rtt),
                    qos_enable: switch_get(s.qos_en),
                    qos_dscp: DSCP_MODES.get(dropdown_selected(s.qos_dscp)).copied().unwrap_or("ef").to_string(),
                    qos_priority: spin_get_int(s.qos_prio) as i64,
                    qos_udp_ports: ports,
                    perf_tuning: switch_get(s.perf_tuning),
                    perf_scheduler: schedulers().get(dropdown_selected(s.perf_sched)).copied().unwrap_or("auto").to_string(),
                    shader_cache_max_gib: spin_get_int(s.shader_max) as i64,
                    nix_daemon_isolation: switch_get(s.nix_daemon_iso),
                    gamemode: switch_get(s.gamemode),
                    thermald: switch_get(s.thermald),
                    irqbalance: switch_get(s.irqbalance),
                    oomd_memory_pressure_limit: spin_get_int(s.oomd_limit) as i64,
                },
            )
        };
        run_async_save(&ctx_ss, None, move || apply_setup_spec(&cfg, &spec));
    });

    let ctx_imp = ctx.clone();
    connect_clicked(import_btn, move || {
        let (win, cfg) = {
            let st = ctx_imp.state.borrow();
            (st.window, st.cfg.clone())
        };
        let ctx2 = ctx_imp.clone();
        open_file_dialog(win, "Import Schema v2 Manifest JSON", move |path| {
            if !ctx2.alive.get() {
                return;
            }
            let c2 = cfg.clone();
            let p2 = PathBuf::from(path);
            run_async_save(&ctx2, None, move || import_manifest_from_file(&c2, &p2));
        });
    });

    let ctx_dg = ctx.clone();
    connect_clicked(detect_gpu_btn, move || {
        let (gpus, prime) = crate::installer::detect_live_gpu_topology();
        let st = ctx_dg.state.borrow();
        if let Some(s) = &st.settings.setup {
            check_set(s.gpu_intel, gpus.iter().any(|g| g == "intel"));
            check_set(s.gpu_amd, gpus.iter().any(|g| g == "amd"));
            check_set(s.gpu_nvidia, gpus.iter().any(|g| g == "nvidia"));
            let p_str = |k: &str| {
                prime
                    .as_ref()
                    .and_then(|o| o.get(k))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            set_editable_text(s.prime_intel, &p_str("intelBusId"));
            set_editable_text(s.prime_amd, &p_str("amdgpuBusId"));
            set_editable_text(s.prime_nvidia, &p_str("nvidiaBusId"));
        }
        drop(st);
        set_status(
            &ctx_dg,
            true,
            &format!(
                "Detected PCI GPUs: {}",
                if gpus.is_empty() { "none / framebuffer".into() } else { gpus.join(", ") }
            ),
        );
    });

    // Raw studio handlers
    let ctx_rr = ctx.clone();
    connect_clicked(raw_reload, move || {
        refresh_settings_config(&ctx_rr);
        set_status(&ctx_rr, true, "Reloaded manifest.json from disk.");
    });

    let ctx_rf = ctx.clone();
    connect_clicked(raw_fmt, move || {
        let raw = text_view_get_text(raw_tv);
        match JsonValue::parse(&raw) {
            Ok(doc) => match validate_manifest(&doc) {
                Ok(()) => {
                    text_view_set_text(raw_tv, &format!("{}\n", doc.to_string_pretty()));
                    set_status(&ctx_rf, true, "JSON syntax and Schema v2 contract verified.");
                }
                Err(errs) => set_status(
                    &ctx_rf,
                    false,
                    &format!("Schema v2 errors: {}", errs.join("; ")),
                ),
            },
            Err(e) => set_status(&ctx_rf, false, &e.to_string()),
        }
    });

    let ctx_rs = ctx.clone();
    connect_clicked(raw_save, move || {
        let (cfg, raw) = {
            let st = ctx_rs.state.borrow();
            (st.cfg.clone(), text_view_get_text(st.settings.raw_tv))
        };
        run_async_save(&ctx_rs, None, move || save_raw_manifest_json(&cfg, &raw));
    });

    let ctx_rb = ctx.clone();
    connect_clicked(raw_restore, move || {
        let (cfg, win) = {
            let st = ctx_rb.state.borrow();
            (st.cfg.clone(), st.window)
        };
        let ctx_go = ctx_rb.clone();
        show_confirm_modal(
            win,
            "Restore Backup Manifest",
            "Overwrite manifest.json with manifest.json.bak?",
            None,
            "Restore .bak",
            true,
            move || {
                let c2 = cfg.clone();
                run_async_save(&ctx_go, None, move || restore_manifest_from_backup(&c2));
            },
            || {},
        );
    });

    add_stack_page(stack, page, "settings", "Configuration");
}

pub(super) fn refresh_settings_config(ctx: &UiContext) {
    let (cfg, raw_tv, cfg_rows_box) = {
        let st = ctx.state.borrow();
        (st.cfg.clone(), st.settings.raw_tv, st.settings.cfg_rows_box)
    };
    let doc = load_or_default_manifest(&cfg);
    let spec = extract_setup_spec(&doc);

    {
        let st = ctx.state.borrow();
        if let Some(s) = &st.settings.setup {
            set_editable_text(s.hostname, &spec.hostname);
            set_editable_text(s.username, &spec.username);
            set_editable_text(s.timezone, &spec.timezone);
            set_editable_text(s.locale, &spec.locale);
            set_editable_text(s.kb_layout, &spec.keyboard_layout);
            set_editable_text(s.kb_variant, &spec.keyboard_variant);
            set_editable_text(s.kb_options, &spec.keyboard_options);
            if let Some(i) = profiles().iter().position(|&x| x == spec.profile) {
                dropdown_set_selected(s.profile, i);
            }
            if let Some(i) = palettes().iter().position(|&x| x == spec.palette) {
                dropdown_set_selected(s.palette, i);
            }
            set_editable_text(s.disk, &spec.disk);
            switch_set(s.encryption, spec.encryption);
            switch_set(s.smartd, spec.smartd);
            switch_set(s.tpm2_unlock, spec.tpm2_unlock);
            set_editable_text(s.tmpfs_root, &spec.tmpfs_root_size);
            set_editable_text(s.tmpfs_tmp, &spec.tmpfs_tmp_size);
            spin_set_val(s.zram_pct, spec.zram_percent as f64);
            spin_set_val(s.zram_max, spec.zram_max_gib as f64);
            if let Some(i) = kernels().iter().position(|&x| x == spec.kernel) {
                dropdown_set_selected(s.kernel, i);
            }
            if let Some(i) = virt_types().iter().position(|&x| x == spec.virtualization) {
                dropdown_set_selected(s.virt, i);
            }
            switch_set(s.fwupd, spec.fwupd);
            switch_set(s.thunderbolt, spec.thunderbolt);
            switch_set(s.sensors, spec.sensors);
            spin_set_val(s.battery_limit, spec.battery_charge_limit.unwrap_or(0) as f64);
            switch_set(s.nvidia_open, spec.nvidia_open);
            check_set(s.gpu_intel, spec.gpus.iter().any(|g| g == "intel"));
            check_set(s.gpu_amd, spec.gpus.iter().any(|g| g == "amd"));
            check_set(s.gpu_nvidia, spec.gpus.iter().any(|g| g == "nvidia"));
            set_editable_text(s.prime_intel, spec.prime_intel.as_deref().unwrap_or(""));
            set_editable_text(s.prime_amd, spec.prime_amd.as_deref().unwrap_or(""));
            set_editable_text(s.prime_nvidia, spec.prime_nvidia.as_deref().unwrap_or(""));
            if let Some(i) = dns_modes().iter().position(|&x| x == spec.dns) {
                dropdown_set_selected(s.dns, i);
            }
            if let Some(i) = dns_over_tls_modes().iter().position(|&x| x == spec.dns_over_tls) {
                dropdown_set_selected(s.dns_dot, i);
            }
            if let Some(i) = dnssec_modes().iter().position(|&x| x == spec.dnssec) {
                dropdown_set_selected(s.dnssec, i);
            }
            switch_set(s.mdns, spec.mdns);
            switch_set(s.mac_rand, spec.mac_randomization);
            switch_set(s.tailscale, spec.tailscale);
            switch_set(s.tcp_bbr, spec.tcp_bbr);
            switch_set(s.mtu_probe, spec.tcp_mtu_probing);
            switch_set(s.sqm_en, spec.sqm_enable);
            spin_set_val(s.sqm_up, spec.sqm_upload_mbit as f64);
            spin_set_val(s.sqm_down, spec.sqm_download_mbit as f64);
            set_editable_text(s.sqm_rtt, &spec.sqm_rtt);
            switch_set(s.qos_en, spec.qos_enable);
            if let Some(i) = DSCP_MODES.iter().position(|&x| x == spec.qos_dscp) {
                dropdown_set_selected(s.qos_dscp, i);
            }
            spin_set_val(s.qos_prio, spec.qos_priority as f64);
            set_editable_text(s.qos_ports, &spec.qos_udp_ports.join(", "));
            switch_set(s.perf_tuning, spec.perf_tuning);
            if let Some(i) = schedulers().iter().position(|&x| x == spec.perf_scheduler) {
                dropdown_set_selected(s.perf_sched, i);
            }
            spin_set_val(s.shader_max, spec.shader_cache_max_gib as f64);
            switch_set(s.nix_daemon_iso, spec.nix_daemon_isolation);
            switch_set(s.gamemode, spec.gamemode);
            switch_set(s.thermald, spec.thermald);
            switch_set(s.irqbalance, spec.irqbalance);
            spin_set_val(s.oomd_limit, spec.oomd_memory_pressure_limit as f64);
        }
    }

    let raw_text = match load_manifest(&cfg.manifest_path.value) {
        Ok(d) => format!("{}\n", d.to_string_pretty()),
        Err(_) => format!("{}\n", doc.to_string_pretty()),
    };
    text_view_set_text(raw_tv, &raw_text);

    clear_box(cfg_rows_box);
    for e in cfg.entries() {
        let row = list_row_box();
        let k = label_markup_single_line(&format!("<b>{}</b>", escape_markup(&e.key)));
        unsafe { gtk_widget_set_size_request(k, 112, -1) };
        let env_pill = code_pill_label(e.env_var);
        let v = code_pill_label(&e.value);
        unsafe { gtk_label_set_ellipsize(v, PANGO_ELLIPSIZE_END) };
        set_expand(v, true, false);
        set_tooltip(v, &e.value);
        let orig = badge_label(e.origin.as_str(), "info");
        box_append(row, k);
        box_append(row, env_pill);
        box_append(row, v);
        box_append(row, orig);
        box_append(cfg_rows_box, row);
    }
}

// ── 12. Graphical System Installer ──────────────────────────────────────────

pub(super) fn build_page_installer(stack: Widget, ctx: &UiContext) {
    let hdr_btns = box_new(false, 8);
    let pf_refresh_btn = tonal_button_new("Re-Scan Hardware");
    let imp_btn = tonal_button_new("Import Preseed...");
    let exp_btn = tonal_button_new("Export Preseed...");
    box_append(hdr_btns, pf_refresh_btn);
    box_append(hdr_btns, imp_btn);
    box_append(hdr_btns, exp_btn);

    let (sw, inner) = page_shell(
        ctx,
        "System Installer",
        "Hardware preflight, live-media protection, Disko GPT/LUKS2/Btrfs partitioning, automatic RAM freeze guards, and bootloader repair.",
        Some(hdr_btns),
    );

    // Stage 1: 2-Column Preflight & Block Storage Safety
    let preflight_panel = panel_box(8);
    box_append(
        preflight_panel,
        section_header_row(
            "1 · Hardware & Freeze-Guard Preflight",
            Some("Automatic RAM throttling, zram swap guard & elevation check"),
            None,
        ),
    );
    let preflight_box = box_new(true, 6);
    box_append(
        preflight_box,
        muted_label("Scanning hardware and privileges asynchronously..."),
    );
    box_append(preflight_panel, preflight_box);

    let disks_panel = panel_box(8);
    box_append(
        disks_panel,
        section_header_row(
            "2 · Target Block Storage",
            Some("Live/mounted disks are locked to prevent accidental erasure"),
            None,
        ),
    );
    let disks_box = box_new(true, 6);
    box_append(disks_box, muted_label("Enumerating block devices..."));
    box_append(disks_panel, disks_box);

    box_append(inner, two_col_split(ctx, preflight_panel, disks_panel, 14, 860));

    // Stage 2: 2-Column Installation Plan Configuration
    let form_panel = panel_box(12);
    box_append(
        form_panel,
        section_header_row(
            "3 · Installation Plan",
            Some("Configure target identity, credentials, encryption, and regional defaults"),
            None,
        ),
    );
    let defaults = InstallerWizardState::new_detected(&ctx.state.borrow().cfg);

    let disk = entry_new("/dev/nvme0n1", &defaults.disk);
    let target_root = entry_new("/mnt", "/mnt");
    let hostname = entry_new("strata", &defaults.hostname);
    let username = entry_new("alice", &defaults.username);
    let pw1 = password_entry_new();
    let pw2 = password_entry_new();
    let pw_hash_lbl = muted_label("No pre-hashed password loaded; will hash with yescrypt.");
    let prof_idx = profiles().iter().position(|&p| p == defaults.profile).unwrap_or(0);
    let profile = dropdown_new(profiles(), prof_idx);
    let palette = dropdown_new(palettes(), 0);
    let encryption = switch_new(defaults.encryption);
    let use_login_pw_luks = check_new("Use primary login password as LUKS2 boot passphrase", true);
    let luks_pw1 = password_entry_new();
    let luks_pw2 = password_entry_new();
    let locale = entry_new("en_US.UTF-8", &defaults.locale);
    let keyboard = entry_new("us", &defaults.keyboard_layout);
    let timezone = entry_new("UTC", &defaults.timezone);
    let dns = dropdown_new(dns_modes(), 0);

    let f_left = box_new(true, 8);
    box_append(f_left, kv_row("Target Whole Disk", disk));
    box_append(f_left, kv_row("Target Mount Root", target_root));
    box_append(f_left, kv_row("System Hostname", hostname));
    box_append(f_left, kv_row("Primary Username", username));
    box_append(f_left, kv_row("Login Password", pw1));
    box_append(f_left, kv_row("Confirm Password", pw2));
    box_append(f_left, kv_row("Hash Status", pw_hash_lbl));

    let f_right = box_new(true, 8);
    box_append(f_right, kv_row("Hardware Profile", profile));
    box_append(f_right, kv_row("Design Palette", palette));
    box_append(f_right, kv_row("LUKS2 Encryption", encryption));
    box_append(f_right, use_login_pw_luks);
    let luks_r1 = kv_row("LUKS Passphrase", luks_pw1);
    let luks_r2 = kv_row("Confirm LUKS", luks_pw2);
    set_visible(luks_r1, false);
    set_visible(luks_r2, false);
    box_append(f_right, luks_r1);
    box_append(f_right, luks_r2);
    box_append(f_right, kv_row("Locale", locale));
    box_append(f_right, kv_row("Keyboard (XKB)", keyboard));
    box_append(f_right, kv_row("Timezone (IANA)", timezone));
    box_append(f_right, kv_row("DNS Policy", dns));

    box_append(form_panel, two_col_split(ctx, f_left, f_right, 16, 860));
    box_append(form_panel, separator_h());

    // Stage 3: Safe Verification & Execution Bar
    let exec_bar = box_new(false, 10);
    let exec_left = box_new(false, 8);
    let stage_btn = tonal_button_new("Validate & Dry-Run Stage");
    let repair_btn = button_new("Repair Existing Target");
    box_append(exec_left, stage_btn);
    box_append(exec_left, repair_btn);
    set_expand(exec_left, true, false);
    let install_btn = danger_button_new("Erase Disk & Install StrataOS");
    box_append(exec_bar, exec_left);
    box_append(exec_bar, install_btn);
    responsive_row(ctx, exec_bar, 720, false);
    box_append(form_panel, exec_bar);
    box_append(inner, form_panel);

    {
        let mut st = ctx.state.borrow_mut();
        st.installer.preflight_box = preflight_box;
        st.installer.disks_box = disks_box;
        st.installer.form = Some(InstallerFormWidgets {
            disk,
            target_root,
            hostname,
            username,
            pw1,
            pw2,
            pw_hash_lbl,
            profile,
            palette,
            encryption,
            use_login_pw_luks,
            luks_pw1,
            luks_pw2,
            locale,
            keyboard,
            timezone,
            dns,
        });
    }

    connect_check_toggled(use_login_pw_luks, move |shared| {
        let show = !shared && switch_get(encryption);
        set_visible(luks_r1, show);
        set_visible(luks_r2, show);
    });
    connect_switch_active(encryption, move |enc| {
        let show = enc && !check_get(use_login_pw_luks);
        set_visible(luks_r1, show);
        set_visible(luks_r2, show);
    });

    let ctx_pf = ctx.clone();
    connect_clicked(pf_refresh_btn, move || {
        ctx_pf.state.borrow_mut().installer.preseed_imported = false;
        trigger_async_preflight(&ctx_pf, Some("Re-scanned system hardware and block devices."));
    });

    let read_inst_state = {
        let ctx_r = ctx.clone();
        move || -> InstallerWizardState {
            let st = ctx_r.state.borrow();
            let f = st.installer.form.as_ref().unwrap();
            InstallerWizardState {
                disk: get_editable_text(f.disk),
                hostname: get_editable_text(f.hostname),
                username: get_editable_text(f.username),
                password: get_editable_text(f.pw1),
                password_confirm: get_editable_text(f.pw2),
                password_hash: st.installer.pw_hash_cache.clone(),
                profile: profiles().get(dropdown_selected(f.profile)).copied().unwrap_or("desktop").to_string(),
                palette: palettes().get(dropdown_selected(f.palette)).copied().unwrap_or("obsidian-cyan").to_string(),
                encryption: switch_get(f.encryption),
                use_login_pw_for_luks: check_get(f.use_login_pw_luks),
                luks_password: get_editable_text(f.luks_pw1),
                luks_password_confirm: get_editable_text(f.luks_pw2),
                locale: get_editable_text(f.locale),
                keyboard_layout: get_editable_text(f.keyboard),
                timezone: get_editable_text(f.timezone),
                dns_mode: dns_modes().get(dropdown_selected(f.dns)).copied().unwrap_or("system").to_string(),
                gpus: st.installer.gpus_cache.clone(),
                prime: st.installer.prime_cache.clone(),
                target_root: PathBuf::from(get_editable_text(f.target_root)),
            }
        }
    };

    let ctx_im = ctx.clone();
    connect_clicked(imp_btn, move || {
        let win = ctx_im.state.borrow().window;
        let ctx2 = ctx_im.clone();
        open_file_dialog(win, "Import StrataOS Preseed JSON", move |path| {
            if !ctx2.alive.get() {
                return;
            }
            match InstallerWizardState::from_preseed_file(&PathBuf::from(&path)) {
                Ok((loaded, warns)) => {
                    let widgets = {
                        let mut st = ctx2.state.borrow_mut();
                        st.installer.pw_hash_cache = loaded.password_hash.clone();
                        st.installer.gpus_cache = loaded.gpus.clone();
                        st.installer.prime_cache = loaded.prime.clone();
                        st.installer.preseed_imported = true;
                        st.installer.form.as_ref().map(|f| {
                            (
                                f.disk,
                                f.hostname,
                                f.username,
                                f.pw1,
                                f.pw2,
                                f.pw_hash_lbl,
                                f.profile,
                                f.palette,
                                f.encryption,
                                f.use_login_pw_luks,
                                f.luks_pw1,
                                f.luks_pw2,
                                f.locale,
                                f.keyboard,
                                f.timezone,
                                f.dns,
                            )
                        })
                    };
                    if let Some((
                        disk_w,
                        host_w,
                        user_w,
                        pw1_w,
                        pw2_w,
                        pw_hash_lbl,
                        prof_w,
                        pal_w,
                        enc_w,
                        use_login_w,
                        luks1_w,
                        luks2_w,
                        loc_w,
                        kb_w,
                        tz_w,
                        dns_w,
                    )) = widgets
                    {
                        set_editable_text(disk_w, &loaded.disk);
                        set_editable_text(host_w, &loaded.hostname);
                        set_editable_text(user_w, &loaded.username);
                        set_editable_text(pw1_w, &loaded.password);
                        set_editable_text(pw2_w, &loaded.password_confirm);
                        if !loaded.password_hash.is_empty() {
                            label_set_text(pw_hash_lbl, "Loaded pre-hashed passwordHash from preseed.");
                        } else {
                            label_set_text(pw_hash_lbl, "No pre-hashed password loaded; will hash with yescrypt.");
                        }
                        if let Some(i) = profiles().iter().position(|&x| x == loaded.profile) {
                            dropdown_set_selected(prof_w, i);
                        }
                        if let Some(i) = palettes().iter().position(|&x| x == loaded.palette) {
                            dropdown_set_selected(pal_w, i);
                        }
                        switch_set(enc_w, loaded.encryption);
                        check_set(use_login_w, loaded.use_login_pw_for_luks);
                        let show_luks = loaded.encryption && !loaded.use_login_pw_for_luks;
                        set_visible(luks_r1, show_luks);
                        set_visible(luks_r2, show_luks);
                        set_editable_text(luks1_w, &loaded.luks_password);
                        set_editable_text(luks2_w, &loaded.luks_password_confirm);
                        set_editable_text(loc_w, &loaded.locale);
                        set_editable_text(kb_w, &loaded.keyboard_layout);
                        set_editable_text(tz_w, &loaded.timezone);
                        if let Some(i) = dns_modes().iter().position(|&x| x == loaded.dns_mode) {
                            dropdown_set_selected(dns_w, i);
                        }
                    }
                    let msg = if warns.is_empty() {
                        format!("Imported preseed configuration from {}", path)
                    } else {
                        format!("Imported {} (Warning: {})", path, warns.join("; "))
                    };
                    set_status(&ctx2, true, &msg);
                }
                Err(errs) => set_status(&ctx2, false, &errs.join("\n")),
            }
        });
    });

    let read_exp = read_inst_state.clone();
    let ctx_ex = ctx.clone();
    connect_clicked(exp_btn, move || {
        let wiz = read_exp();
        let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
        if let Err(errs) = wiz.validate(&mounts, false) {
            set_status(&ctx_ex, false, &errs.join("\n"));
            return;
        }
        let win = ctx_ex.state.borrow().window;
        let ctx2 = ctx_ex.clone();
        save_file_dialog(
            win,
            "Export Schema v2 Preseed JSON",
            "strata-preseed.json",
            move |path| {
                if !ctx2.alive.get() {
                    return;
                }
                let wiz_bg = wiz.clone();
                let path_display = path.clone();
                run_async_action(
                    &ctx2,
                    "Hashing password & exporting preseed JSON...",
                    None,
                    false,
                    vec![],
                    move || {
                        wiz_bg.export_preseed_file(&PathBuf::from(&path_display))?;
                        Ok(format!(
                            "Exported Schema v2 preseed to {} (mode 0600, plaintext passwords omitted).",
                            path_display
                        ))
                    },
                );
            },
        );
    });

    let read_st = read_inst_state.clone();
    let ctx_st = ctx.clone();
    connect_clicked(stage_btn, move || {
        let wiz = read_st();
        let cfg = ctx_st.state.borrow().cfg.clone();
        run_async_action(
            &ctx_st,
            "Validating & staging dry-run installation plan...",
            None,
            false,
            vec![],
            move || {
                let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
                if let Err(errs) = wiz.validate(&mounts, false) {
                    return Err(errs.join("\n"));
                }
                let doc = wiz.to_preseed_doc().map_err(|e| e.join("\n"))?;
                stage_dry_run_install(&cfg, &doc, &wiz.target_root)
                    .map_err(|e| e.join("\n"))?;
                Ok(format!(
                    "Validated Schema v2 plan for '{}' (dry-run staged at {}).",
                    wiz.disk,
                    wiz.target_root.display()
                ))
            },
        );
    });

    let read_rep = read_inst_state.clone();
    let ctx_rep = ctx.clone();
    connect_clicked(repair_btn, move || {
        let wiz = read_rep();
        let (cfg, win) = {
            let st = ctx_rep.state.borrow();
            (st.cfg.clone(), st.window)
        };
        let ctx_go = ctx_rep.clone();
        let root = wiz.target_root.clone();
        show_confirm_modal(
            win,
            "Confirm Target Repair",
            &format!(
                "Repair machine-id and re-run nixos-install bootloader setup on '{}'?",
                root.display()
            ),
            None,
            "Repair Target",
            false,
            move || {
                let c = cfg.clone();
                let r = root.clone();
                spawn_background_task(&ctx_go, "Repairing target installation...", move |tx| {
                    let res = execute_repair_with_elevation(&c, &r, &mut |ev| {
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

    let read_in = read_inst_state;
    let ctx_in = ctx.clone();
    connect_clicked(install_btn, move || {
        let wiz = read_in();
        let cfg = ctx_in.state.borrow().cfg.clone();
        let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
        if let Err(errs) = wiz.validate(&mounts, !cfg.dry_run.value) {
            set_status(&ctx_in, false, &errs.join("\n"));
            return;
        }
        let summary = format!(
            "DESTRUCTIVE OPERATION: Format and ERASE ALL DATA on {} and install StrataOS 2.0?",
            wiz.disk
        );
        let plan_detail = format!(
            "Target Disk:      {} (ALL DATA WILL BE ERASED)\nTarget Root:      {}\nHostname / User:  {} / {}\nHardware Profile: {}\nDesign Palette:   {}\nLUKS2 Encryption: {}\nLocalization:     {}, keymap={}, tz={}\nDNS Policy:       {}\nSimulation Mode:  {}",
            wiz.disk,
            wiz.target_root.display(),
            wiz.hostname,
            wiz.username,
            wiz.profile,
            wiz.palette,
            if wiz.encryption { "Enabled" } else { "Disabled" },
            wiz.locale,
            wiz.keyboard_layout,
            wiz.timezone,
            wiz.dns_mode,
            cfg.dry_run.value
        );
        let win = ctx_in.state.borrow().window;
        let ctx_go = ctx_in.clone();
        show_confirm_modal(
            win,
            "Confirm StrataOS Installation",
            &summary,
            Some(&plan_detail),
            "Erase Disk & Install StrataOS",
            true,
            move || {
                let c = cfg.clone();
                let w = wiz.clone();
                spawn_background_task(&ctx_go, "Installing StrataOS 2.0...", move |tx| {
                    let res = match w.to_preseed_doc() {
                        Ok(d) => execute_install_with_elevation(&c, &d, &w.target_root, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        }),
                        Err(errs) => Err(errs.join("\n")),
                    };
                    let _ = tx.send(match res {
                        Ok(msg) => WorkerMsg::Finished { ok: true, summary: msg },
                        Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                    });
                });
            },
            || {},
        );
    });

    add_stack_page(stack, sw, "installer", "System Installer");
}

pub(super) fn render_installer_preflight(ctx: &UiContext, pf: &PreflightReport) {
    let (pf_box, disks_box, disk_entry) = {
        let mut st = ctx.state.borrow_mut();
        if !st.installer.preseed_imported {
            st.installer.gpus_cache = pf.gpus.clone();
            st.installer.prime_cache = pf.prime.clone();
        }
        let d_entry = st
            .installer
            .form
            .as_ref()
            .map(|f| f.disk)
            .unwrap_or(Widget::NULL);
        (st.installer.preflight_box, st.installer.disks_box, d_entry)
    };

    clear_box(pf_box);
    let rows = [
        (
            "Privileges",
            if pf.can_elevate { "ok" } else { "warn" },
            if pf.is_root {
                "Running as root (direct Disko & nixos-install)".into()
            } else if pf.has_passwordless_sudo {
                "Unprivileged GUI · passwordless sudo ready for backend".into()
            } else if pf.can_elevate {
                "Unprivileged GUI · Polkit (pkexec) ready for backend".into()
            } else {
                "Non-root (Dry-Run & Preseed available; sudo/pkexec needed to install)".into()
            },
        ),
        (
            "Firmware",
            if pf.uefi_booted { "ok" } else { "warn" },
            if pf.uefi_booted {
                "UEFI active (systemd-boot supported)".into()
            } else {
                "Legacy BIOS (UEFI recommended)".into()
            },
        ),
        (
            "RAM & Guard",
            "ok",
            format!(
                "{} · {} GiB RAM · {} · {}",
                pf.cpu_uarch,
                pf.memory_gib,
                if pf.has_battery { "Battery" } else { "AC Power" },
                pf.resource_profile.summary
            ),
        ),
        (
            "Network",
            if pf.network_online { "ok" } else { "warn" },
            if pf.network_online {
                format!("Online ({})", pf.network_interfaces.join(", "))
            } else {
                "Offline / no active interface".into()
            },
        ),
        (
            "Source Flake",
            if pf.flake_found { "ok" } else { "fail" },
            format!(
                "{} ({})",
                pf.flake_dir,
                if pf.flake_found { "verified" } else { "missing flake.nix" }
            ),
        ),
        (
            "PCI Graphics",
            "ok",
            format!(
                "{}{}",
                if pf.gpus.is_empty() { "framebuffer".into() } else { pf.gpus.join(" + ") },
                if pf.prime.is_some() { " (Hybrid PRIME)" } else { "" }
            ),
        ),
    ];

    for (k, st_badge, val) in rows {
        let r = list_row_box();
        let b = badge_label(&st_badge.to_ascii_uppercase(), st_badge);
        let kl = label_markup_single_line(&format!("<b>{}</b>", escape_markup(k)));
        unsafe { gtk_widget_set_size_request(kl, 88, -1) };
        let vl = muted_label(&val);
        unsafe { gtk_label_set_wrap(vl, 1) };
        set_expand(vl, true, false);
        box_append(r, b);
        box_append(r, kl);
        box_append(r, vl);
        box_append(pf_box, r);
    }

    clear_box(disks_box);
    if pf.disks.is_empty() {
        box_append(
            disks_box,
            empty_state_box(
                "drive-harddisk-symbolic",
                "No Block Storage Devices Detected",
                "No eligible block devices were found under /sys/block.",
            ),
        );
    } else {
        for d in &pf.disks {
            let r = list_row_box();
            let badge = if d.is_live_media {
                badge_label("PROTECTED", "warn")
            } else if d.read_only {
                badge_label("READ-ONLY", "warn")
            } else {
                badge_label("AVAILABLE", "ok")
            };
            let parts = if d.partitions.is_empty() {
                "unpartitioned".into()
            } else {
                d.partitions.join(", ")
            };
            let info = box_new(true, 4);
            let top_line = box_new(false, 8);
            box_append(top_line, code_pill_label(&d.path));
            box_append(top_line, badge);
            box_append(info, top_line);
            box_append(
                info,
                label_markup_wrap(&format!(
                    "<b>{}</b> · {} ({})",
                    escape_markup(&d.size_gib),
                    escape_markup(&d.model),
                    escape_markup(&d.transport)
                )),
            );
            box_append(info, muted_label(&format!("Partitions: {}", parts)));
            set_expand(info, true, false);

            let sel_btn = tonal_button_new("Select");
            unsafe { gtk_widget_set_valign(sel_btn, GTK_ALIGN_CENTER) };
            set_sensitive(sel_btn, d.eligible());
            let dpath = d.path.clone();
            connect_clicked(sel_btn, move || {
                if !disk_entry.is_null() {
                    set_editable_text(disk_entry, &dpath);
                }
            });

            box_append(r, info);
            box_append(r, sel_btn);
            box_append(disks_box, r);
        }
    }
}
