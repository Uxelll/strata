//! Environment Workspaces: 7. Display & Wayland Monitors, 8. Design Themes, 9. Security & SSH.

use super::{
    add_stack_page, apply_palette_css, kv_row, page_shell, run_async_action, run_async_save,
    section_header_row, two_col_split, UiContext,
};
use crate::contract::{audio_profiles, hardening_levels};
use crate::gtk_ffi::*;
use crate::lifecycle::update_user_password;
use crate::schema::{DESKTOP_MOTION_PROFILES, ROTATIONS, VRR_MODES};
use crate::state::{
    add_ssh_key, clear_monitors, get_desktop_prefs, get_security_status, list_monitors,
    load_or_default_manifest, remove_monitor, remove_ssh_key, set_monitor, update_desktop_prefs,
    update_security_spec, DesktopDisplayPrefs, MonitorConfig, SecurityPolicySpec,
};
use crate::theme::{apply_theme, current_theme_id, get_theme, theme_catalogue, ThemeMeta};

// ── 7. Display & Wayland Monitors ───────────────────────────────────────────

pub(super) fn build_page_display(stack: Widget, ctx: &UiContext) {
    let (sw, inner) = page_shell(
        ctx,
        "Display & Wayland Monitors",
        "Manage KWin Wayland compositor motion profile and declarative multi-monitor layout overrides.",
        None,
    );

    // Left: Configured Topology & Motion Profile
    let left_col = box_new(true, 14);

    let motion_panel = panel_box(10);
    let m_ctrl = box_new(false, 8);
    let motion_btn = primary_button_new("Apply");
    box_append(m_ctrl, motion_btn);
    box_append(
        motion_panel,
        section_header_row(
            "Desktop & Audio Experience",
            Some("KWin motion cadence, PipeWire latency, Night Light & KDE Connect"),
            Some(m_ctrl),
        ),
    );
    let motion_dd = dropdown_new(DESKTOP_MOTION_PROFILES, 0);
    let audio_dd = dropdown_new(audio_profiles(), 0);
    let night_light_sw = switch_new(false);
    let night_light_spin = spin_new(1500.0, 6500.0, 100.0, 3500.0);
    let kde_connect_sw = switch_new(false);
    box_append(motion_panel, kv_row("Motion Profile", motion_dd));
    box_append(motion_panel, kv_row("PipeWire Audio Latency", audio_dd));
    box_append(motion_panel, kv_row("Night Light (KWin)", night_light_sw));
    box_append(motion_panel, kv_row("Night Light Temp (K)", night_light_spin));
    box_append(motion_panel, kv_row("KDE Connect", kde_connect_sw));
    box_append(left_col, motion_panel);

    let list_panel = panel_box(10);
    let clear_btn = danger_button_new("Clear Overrides");
    box_append(
        list_panel,
        section_header_row(
            "Declared Monitor Outputs",
            Some("Click Edit on an output to load it into the editor"),
            Some(clear_btn),
        ),
    );
    let list_box = box_new(true, 6);
    box_append(list_panel, list_box);
    box_append(left_col, list_panel);

    // Right: Output Editor Panel
    let edit_panel = panel_box(10);
    let add_mon_btn = primary_button_new("Save Output");
    box_append(
        edit_panel,
        section_header_row(
            "Monitor Output Editor",
            Some("Add or update a Wayland connector override"),
            Some(add_mon_btn),
        ),
    );
    let out_e = entry_new("DP-1, HDMI-A-1, eDP-1", "");
    let mode_e = entry_new("2560x1440@165 or preferred", "preferred");
    let pos_e = entry_new("0,0 or auto", "auto");
    let scale_e = entry_new("1, 1.25, 1.5", "1");
    let vrr_dd = dropdown_new(VRR_MODES, 0);
    let rot_dd = dropdown_new(ROTATIONS, 0);
    box_append(edit_panel, kv_row("Connector", out_e));
    box_append(edit_panel, kv_row("Mode / Refresh", mode_e));
    box_append(edit_panel, kv_row("Logical Position", pos_e));
    box_append(edit_panel, kv_row("Scale Factor", scale_e));
    box_append(edit_panel, kv_row("VRR Policy", vrr_dd));
    box_append(edit_panel, kv_row("Rotation", rot_dd));

    box_append(inner, two_col_split(ctx, left_col, edit_panel, 16, 780));

    {
        let mut st = ctx.state.borrow_mut();
        st.display.motion_dd = motion_dd;
        st.display.audio_dd = audio_dd;
        st.display.kde_connect_sw = kde_connect_sw;
        st.display.night_light_sw = night_light_sw;
        st.display.night_light_spin = night_light_spin;
        st.display.out_entry = out_e;
        st.display.mode_entry = mode_e;
        st.display.pos_entry = pos_e;
        st.display.scale_entry = scale_e;
        st.display.vrr_dd = vrr_dd;
        st.display.rot_dd = rot_dd;
        st.display.list_box = list_box;
    }

    let ctx_m = ctx.clone();
    connect_clicked(motion_btn, move || {
        let (cfg, prefs) = {
            let st = ctx_m.state.borrow();
            let mp = DESKTOP_MOTION_PROFILES
                .get(dropdown_selected(st.display.motion_dd))
                .copied()
                .unwrap_or("standard")
                .to_string();
            let ap = audio_profiles()
                .get(dropdown_selected(st.display.audio_dd))
                .copied()
                .unwrap_or("balanced")
                .to_string();
            (
                st.cfg.clone(),
                DesktopDisplayPrefs {
                    motion_profile: mp,
                    audio_profile: ap,
                    kde_connect: switch_get(st.display.kde_connect_sw),
                    night_light_enable: switch_get(st.display.night_light_sw),
                    night_light_temperature: spin_get_int(st.display.night_light_spin) as i64,
                },
            )
        };
        run_async_save(&ctx_m, None, move || update_desktop_prefs(&cfg, &prefs));
    });

    let ctx_a = ctx.clone();
    connect_clicked(add_mon_btn, move || {
        let (cfg, mon) = {
            let st = ctx_a.state.borrow();
            (
                st.cfg.clone(),
                MonitorConfig {
                    output: get_editable_text(st.display.out_entry),
                    mode: get_editable_text(st.display.mode_entry),
                    position: get_editable_text(st.display.pos_entry),
                    scale: get_editable_text(st.display.scale_entry),
                    vrr: VRR_MODES
                        .get(dropdown_selected(st.display.vrr_dd))
                        .copied()
                        .unwrap_or("automatic")
                        .to_string(),
                    rotation: ROTATIONS
                        .get(dropdown_selected(st.display.rot_dd))
                        .copied()
                        .unwrap_or("normal")
                        .to_string(),
                },
            )
        };
        run_async_save(&ctx_a, None, move || set_monitor(&cfg, mon));
    });

    let ctx_c = ctx.clone();
    connect_clicked(clear_btn, move || {
        let (cfg, win) = {
            let st = ctx_c.state.borrow();
            (st.cfg.clone(), st.window)
        };
        let ctx_go = ctx_c.clone();
        show_confirm_modal(
            win,
            "Clear Monitor Overrides",
            "Remove all declarative monitor overrides and revert to automatic KWin Wayland layout?",
            None,
            "Clear All",
            true,
            move || {
                let c2 = cfg.clone();
                run_async_save(&ctx_go, None, move || clear_monitors(&c2));
            },
            || {},
        );
    });

    add_stack_page(stack, sw, "display", "Display & Monitors");
}

pub(super) fn refresh_display(ctx: &UiContext) {
    let (
        cfg,
        motion_dd,
        audio_dd,
        kde_connect_sw,
        nl_sw,
        nl_spin,
        list_box,
        out_e,
        mode_e,
        pos_e,
        scale_e,
        vrr_dd,
        rot_dd,
    ) = {
        let st = ctx.state.borrow();
        (
            st.cfg.clone(),
            st.display.motion_dd,
            st.display.audio_dd,
            st.display.kde_connect_sw,
            st.display.night_light_sw,
            st.display.night_light_spin,
            st.display.list_box,
            st.display.out_entry,
            st.display.mode_entry,
            st.display.pos_entry,
            st.display.scale_entry,
            st.display.vrr_dd,
            st.display.rot_dd,
        )
    };
    let doc = load_or_default_manifest(&cfg);
    let dp = get_desktop_prefs(&doc);
    if let Some(idx) = DESKTOP_MOTION_PROFILES
        .iter()
        .position(|&m| m == dp.motion_profile)
    {
        dropdown_set_selected(motion_dd, idx);
    }
    if let Some(idx) = audio_profiles().iter().position(|&a| a == dp.audio_profile) {
        dropdown_set_selected(audio_dd, idx);
    }
    switch_set(kde_connect_sw, dp.kde_connect);
    switch_set(nl_sw, dp.night_light_enable);
    spin_set_val(nl_spin, dp.night_light_temperature as f64);

    clear_box(list_box);
    let mons = list_monitors(&doc);
    if mons.is_empty() {
        box_append(
            list_box,
            empty_state_box(
                "video-display-symbolic",
                "Automatic Wayland Layout",
                "Managed automatically by KWin Wayland with capability-checked VRR. Add an override on the right.",
            ),
        );
    } else {
        for m in mons {
            let row = list_row_box();
            let info = box_new(true, 4);
            let top = box_new(false, 8);
            box_append(top, code_pill_label(&m.output));
            box_append(top, label_single_line(&m.mode));
            box_append(info, top);
            box_append(
                info,
                muted_label(&format!(
                    "pos={} · scale={} · vrr={} · rot={}",
                    m.position, m.scale, m.vrr, m.rotation
                )),
            );
            set_expand(info, true, false);

            let edit_btn = tonal_button_new("Edit");
            let m_edit = m.clone();
            connect_clicked(edit_btn, move || {
                set_editable_text(out_e, &m_edit.output);
                set_editable_text(mode_e, &m_edit.mode);
                set_editable_text(pos_e, &m_edit.position);
                set_editable_text(scale_e, &m_edit.scale);
                if let Some(i) = VRR_MODES.iter().position(|&v| v == m_edit.vrr) {
                    dropdown_set_selected(vrr_dd, i);
                }
                if let Some(i) = ROTATIONS.iter().position(|&r| r == m_edit.rotation) {
                    dropdown_set_selected(rot_dd, i);
                }
            });

            let rm_btn = danger_button_new("Remove");
            let out_name = m.output;
            let c = cfg.clone();
            let ctx_r = ctx.clone();
            connect_clicked(rm_btn, move || {
                let c2 = c.clone();
                let o2 = out_name.clone();
                run_async_save(&ctx_r, None, move || remove_monitor(&c2, &o2));
            });

            box_append(row, info);
            box_append(row, edit_btn);
            box_append(row, rm_btn);
            box_append(list_box, row);
        }
    }
}

// ── 8. WCAG 2.1 AAA Dual-Polarity Design Themes ─────────────────────────────

pub(super) fn build_page_themes(stack: Widget, ctx: &UiContext) {
    let (sw, inner) = page_shell(
        ctx,
        "Design Themes",
        "Seven mathematically verified WCAG 2.1 AAA palettes synchronized across KDE Plasma 6, GTK 3/4, Kitty, btop, Neovim, and this app.",
        None,
    );

    let active_panel = panel_box(6);
    let active_lbl = section_label("Active Palette");
    box_append(active_panel, active_lbl);
    box_append(
        active_panel,
        muted_label(
            "Apply Live previews immediately across your session without editing manifest.json. Apply & Persist commits to manifest.json.",
        ),
    );
    box_append(inner, active_panel);

    let themes_box = box_new(true, 16);
    box_append(inner, themes_box);

    {
        let mut st = ctx.state.borrow_mut();
        st.themes.active_lbl = active_lbl;
        st.themes.themes_box = themes_box;
    }

    add_stack_page(stack, sw, "themes", "Design Themes");
}

fn build_palette_grid(
    ctx: &UiContext,
    palettes: &[&'static ThemeMeta],
    active_id: &str,
) -> Widget {
    let (cfg, provider) = {
        let st = ctx.state.borrow();
        (st.cfg.clone(), st.css_provider)
    };
    let grid = unsafe { gtk_grid_new() };
    unsafe {
        gtk_grid_set_row_spacing(grid, 12);
        gtk_grid_set_column_spacing(grid, 12);
        gtk_grid_set_column_homogeneous(grid, 1);
    }

    for (idx, t) in palettes.iter().enumerate() {
        let card = panel_box(10);
        if t.id == active_id {
            add_css(card, "strata-panel-active");
        }

        // Top color swatch bar spanning full card width
        let swatch_bar = box_new(false, 0);
        add_css(swatch_bar, "strata-swatch-bar");
        unsafe { gtk_box_set_homogeneous(swatch_bar, 1) };
        box_append(
            swatch_bar,
            swatch_chip(&format!("strata-swatch-{}-bg", t.id), &format!("Canvas bg0: {}", t.bg0)),
        );
        box_append(
            swatch_bar,
            swatch_chip(
                &format!("strata-swatch-{}-surface", t.id),
                &format!("Surface: {}", t.surface),
            ),
        );
        box_append(
            swatch_bar,
            swatch_chip(
                &format!("strata-swatch-{}-primary", t.id),
                &format!("Primary Accent: {}", t.primary),
            ),
        );
        box_append(
            swatch_bar,
            swatch_chip(
                &format!("strata-swatch-{}-fg", t.id),
                &format!("Foreground fg0: {}", t.fg0),
            ),
        );
        box_append(card, swatch_bar);

        // Title & Contrast Row
        let title_row = box_new(false, 8);
        let name_lbl = label_markup_single_line(&format!("<b>{}</b>", escape_markup(t.name)));
        set_expand(name_lbl, true, false);
        box_append(title_row, name_lbl);
        box_append(title_row, code_pill_label(&format!("AAA {}", t.contrast)));
        if t.id == active_id {
            box_append(title_row, badge_label("ACTIVE", "ok"));
        }
        box_append(card, title_row);

        let desc = muted_label(&format!("{} — {}", t.family, t.description));
        box_append(card, desc);

        // Footer: ID pill + Apply Live / Apply & Persist (instant CSS preview + async sync)
        let foot = box_new(false, 8);
        let id_pill = code_pill_label(t.id);
        let spacer = box_new(false, 0);
        set_expand(spacer, true, false);
        let live_btn = tonal_button_new("Apply Live");
        let persist_btn = primary_button_new("Apply & Persist");

        let tid = t.id;
        let c1 = cfg.clone();
        let ctx1 = ctx.clone();
        connect_clicked(live_btn, move || {
            // Instant 0ms live preview in GTK, then async multi-toolkit sync off main thread
            apply_palette_css(provider, tid);
            let c_bg = c1.clone();
            run_async_action(
                &ctx1,
                &format!("Syncing '{}' across desktop toolkits...", tid),
                Some(tid.to_string()),
                true,
                vec![],
                move || apply_theme(&c_bg, tid, false),
            );
        });

        let c2 = cfg.clone();
        let ctx2 = ctx.clone();
        connect_clicked(persist_btn, move || {
            apply_palette_css(provider, tid);
            let c_bg = c2.clone();
            run_async_action(
                &ctx2,
                &format!("Persisting '{}' and syncing desktop toolkits...", tid),
                Some(tid.to_string()),
                true,
                vec![],
                move || apply_theme(&c_bg, tid, true),
            );
        });

        box_append(foot, id_pill);
        box_append(foot, spacer);
        box_append(foot, live_btn);
        box_append(foot, persist_btn);
        box_append(card, foot);

        let col = (idx % 2) as i32;
        let row = (idx / 2) as i32;
        unsafe { gtk_grid_attach(grid, card, col, row, 1, 1) };
    }
    grid
}

pub(super) fn refresh_themes(ctx: &UiContext) {
    let (cfg, active_lbl, themes_box) = {
        let st = ctx.state.borrow();
        (st.cfg.clone(), st.themes.active_lbl, st.themes.themes_box)
    };
    let active_id = current_theme_id(&cfg);
    let active_meta = get_theme(&active_id);
    label_set_text(
        active_lbl,
        &format!(
            "Active Palette: {} ({}) · {} polarity · WCAG AAA {}",
            active_meta.name, active_meta.id, active_meta.mode, active_meta.contrast
        ),
    );

    clear_box(themes_box);

    let dark_palettes: Vec<&ThemeMeta> = theme_catalogue()
        .iter()
        .filter(|t| t.mode == "dark")
        .collect();
    let light_palettes: Vec<&ThemeMeta> = theme_catalogue()
        .iter()
        .filter(|t| t.mode == "light")
        .collect();

    let dark_sec = box_new(true, 10);
    box_append(
        dark_sec,
        section_header_row(
            "Dark Architectural Palettes",
            Some("Low-glare dark surfaces (15.41:1 – 16.82:1 body contrast)"),
            Some(code_pill_label(&format!("{} themes", dark_palettes.len()))),
        ),
    );
    box_append(dark_sec, build_palette_grid(ctx, &dark_palettes, &active_id));
    box_append(themes_box, dark_sec);

    let light_sec = box_new(true, 10);
    box_append(
        light_sec,
        section_header_row(
            "Daylight High-Contrast Palettes",
            Some("True paper-white & editorial ivory daylight palettes (15.65:1 – 17.06:1 contrast)"),
            Some(code_pill_label(&format!("{} themes", light_palettes.len()))),
        ),
    );
    box_append(light_sec, build_palette_grid(ctx, &light_palettes, &active_id));
    box_append(themes_box, light_sec);
}

// ── 9. Security, OpenSSH & Persistent Passwords ─────────────────────────────

fn has_extra_user_ssh_keys(doc: &crate::json::JsonValue) -> bool {
    doc.get("extraUsers")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter().any(|u| {
                u.get("authorizedKeys")
                    .and_then(|k| k.as_array())
                    .map(|keys| {
                        keys.iter()
                            .any(|k| !k.as_str().unwrap_or("").trim().is_empty())
                    })
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

fn parse_port_csv(raw: &str) -> Vec<String> {
    raw.split(|c: char| c == ',' || c.is_whitespace())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

pub(super) fn build_page_security(stack: Widget, ctx: &UiContext) {
    let (sw, inner) = page_shell(
        ctx,
        "Security, OpenSSH & Passwords",
        "Manage kernel hardening tiers, nftables firewall ports, AppArmor, USBGuard, FIDO2, OpenSSH, and 0600 yescrypt passwords.",
        None,
    );

    // Left Column: Host Hardening Policy + Authorized SSH Keys
    let left_col = box_new(true, 14);

    let pol_panel = panel_box(10);
    let save_pol_btn = primary_button_new("Save Policy");
    box_append(
        pol_panel,
        section_header_row(
            "Host Hardening & OpenSSH",
            Some("Declarative security posture in manifest.json"),
            Some(save_pol_btn),
        ),
    );
    let hard_dd = dropdown_new(hardening_levels(), 1);
    let fw_sw = switch_new(true);
    let tcp_ports_entry = entry_new("e.g. 8080, 8000-8010", "");
    let udp_ports_entry = entry_new("e.g. 51820, 60000-60010", "");
    let apparmor_sw = switch_new(false);
    let usbguard_sw = switch_new(false);
    let fido2_sw = switch_new(false);
    let ssh_sw = switch_new(false);
    let ssh_port_spin = spin_new(1.0, 65535.0, 1.0, 22.0);
    let pw_auth_sw = switch_new(true);
    box_append(pol_panel, kv_row("Kernel Hardening Tier", hard_dd));
    box_append(pol_panel, kv_row("Firewall (nftables)", fw_sw));
    box_append(pol_panel, kv_row("Allowed TCP Ports", tcp_ports_entry));
    box_append(pol_panel, kv_row("Allowed UDP Ports", udp_ports_entry));
    box_append(pol_panel, kv_row("AppArmor MAC LSM", apparmor_sw));
    box_append(pol_panel, kv_row("USBGuard Device Policy", usbguard_sw));
    box_append(pol_panel, kv_row("FIDO2 / Security Keys", fido2_sw));
    box_append(pol_panel, kv_row("OpenSSH + Fail2ban", ssh_sw));
    box_append(pol_panel, kv_row("OpenSSH TCP Port", ssh_port_spin));
    box_append(pol_panel, kv_row("SSH Password Auth", pw_auth_sw));

    let lockout_banner = box_new(false, 8);
    add_css(lockout_banner, "strata-danger-callout");
    box_append(lockout_banner, badge_label("LOCKOUT GUARD", "fail"));
    let lo_lbl = label_new(
        "OpenSSH is enabled with password auth disabled and zero authorized keys. Add a public key below before saving.",
    );
    unsafe { gtk_label_set_wrap(lo_lbl, 1) };
    set_expand(lo_lbl, true, false);
    box_append(lockout_banner, lo_lbl);
    set_visible(lockout_banner, false);
    box_append(pol_panel, lockout_banner);
    box_append(left_col, pol_panel);

    let keys_panel = panel_box(10);
    box_append(
        keys_panel,
        section_header_row(
            "Authorized SSH Public Keys",
            Some("Ed25519 / RSA keys authorized for primary user"),
            None,
        ),
    );
    let key_row = box_new(false, 8);
    let key_entry = entry_new("ssh-ed25519 AAAA... user@host", "");
    set_expand(key_entry, true, false);
    let add_key_btn = primary_button_new("Add Key");
    box_append(key_row, key_entry);
    box_append(key_row, add_key_btn);
    box_append(keys_panel, key_row);
    let keys_box = box_new(true, 6);
    box_append(keys_panel, keys_box);
    box_append(left_col, keys_panel);

    // Right Column: Isolated Persistent User Password
    let pw_panel = panel_box(10);
    box_append(
        pw_panel,
        section_header_row(
            "Persistent User Password",
            Some("Hashed with yescrypt and stored isolated at /persist/secrets/<user>.passwd (mode 0600)"),
            None,
        ),
    );
    let iso_note = inset_box(4);
    box_append(
        iso_note,
        muted_label(
            "Plaintext passwords are never written to manifest.json or the Nix store. Hashing and privileged writes run off the UI thread.",
        ),
    );
    box_append(pw_panel, iso_note);

    let pw_user_e = entry_new("Username (defaults to primary user)", "user");
    let pw1_e = password_entry_new();
    let pw2_e = password_entry_new();
    box_append(pw_panel, kv_row("Target Username", pw_user_e));
    box_append(pw_panel, kv_row("New Password", pw1_e));
    box_append(pw_panel, kv_row("Confirm Password", pw2_e));
    let pw_btn = primary_button_new("Update Persistent Password");
    box_append(pw_panel, pw_btn);

    box_append(inner, two_col_split(ctx, left_col, pw_panel, 16, 780));

    {
        let mut st = ctx.state.borrow_mut();
        st.security.hardening_dd = hard_dd;
        st.security.fw_sw = fw_sw;
        st.security.tcp_ports_entry = tcp_ports_entry;
        st.security.udp_ports_entry = udp_ports_entry;
        st.security.apparmor_sw = apparmor_sw;
        st.security.usbguard_sw = usbguard_sw;
        st.security.fido2_sw = fido2_sw;
        st.security.ssh_sw = ssh_sw;
        st.security.ssh_port_spin = ssh_port_spin;
        st.security.pw_auth_sw = pw_auth_sw;
        st.security.lockout_banner = lockout_banner;
        st.security.new_key_entry = key_entry;
        st.security.keys_box = keys_box;
        st.security.pw_user_entry = pw_user_e;
        st.security.pw1_entry = pw1_e;
        st.security.pw2_entry = pw2_e;
    }

    // Live lockout-guard preview when toggling SSH switches
    let update_lockout = {
        let ctx_l = ctx.clone();
        move || {
            let (cfg, ssh_on, pw_on, banner) = {
                let st = ctx_l.state.borrow();
                (
                    st.cfg.clone(),
                    switch_get(st.security.ssh_sw),
                    switch_get(st.security.pw_auth_sw),
                    st.security.lockout_banner,
                )
            };
            let doc = load_or_default_manifest(&cfg);
            let ss = get_security_status(&doc);
            set_visible(
                banner,
                ssh_on && !pw_on && ss.authorized_keys.is_empty() && !has_extra_user_ssh_keys(&doc),
            );
        }
    };
    let ul1 = update_lockout.clone();
    connect_switch_active(ssh_sw, move |_| ul1());
    connect_switch_active(pw_auth_sw, move |_| update_lockout());

    let ctx_sp = ctx.clone();
    connect_clicked(save_pol_btn, move || {
        let (cfg, win, spec) = {
            let st = ctx_sp.state.borrow();
            let h_idx = dropdown_selected(st.security.hardening_dd);
            let level = hardening_levels().get(h_idx).copied().unwrap_or("standard").to_string();
            (
                st.cfg.clone(),
                st.window,
                SecurityPolicySpec {
                    hardening: level,
                    firewall: switch_get(st.security.fw_sw),
                    allowed_tcp_ports: parse_port_csv(&get_editable_text(st.security.tcp_ports_entry)),
                    allowed_udp_ports: parse_port_csv(&get_editable_text(st.security.udp_ports_entry)),
                    apparmor: switch_get(st.security.apparmor_sw),
                    usb_guard: switch_get(st.security.usbguard_sw),
                    fido2: switch_get(st.security.fido2_sw),
                    ssh_enable: switch_get(st.security.ssh_sw),
                    ssh_port: spin_get_int(st.security.ssh_port_spin) as i64,
                    password_authentication: switch_get(st.security.pw_auth_sw),
                },
            )
        };
        let tcp_str = if spec.allowed_tcp_ports.is_empty() {
            "none".to_string()
        } else {
            spec.allowed_tcp_ports.join(", ")
        };
        let udp_str = if spec.allowed_udp_ports.is_empty() {
            "none".to_string()
        } else {
            spec.allowed_udp_ports.join(", ")
        };
        let summary = format!(
            "Hardening: {}\nFirewall (nftables): {}\nAllowed TCP Ports: {}\nAllowed UDP Ports: {}\nAppArmor: {}\nUSBGuard: {}\nFIDO2 Keys: {}\nOpenSSH + Fail2ban: {} (port {})\nSSH Password Auth: {}",
            spec.hardening,
            if spec.firewall { "Enabled" } else { "Disabled" },
            tcp_str,
            udp_str,
            if spec.apparmor { "Enabled" } else { "Disabled" },
            if spec.usb_guard { "Enabled" } else { "Disabled" },
            if spec.fido2 { "Enabled" } else { "Disabled" },
            if spec.ssh_enable { "Enabled" } else { "Disabled" },
            spec.ssh_port,
            if spec.password_authentication { "Enabled" } else { "Key-only" },
        );
        let danger = !spec.firewall;
        let ctx_go = ctx_sp.clone();
        show_confirm_modal(
            win,
            "Confirm Security Policy Update",
            "Write updated host security & OpenSSH policy to manifest.json?",
            Some(&summary),
            "Save Security Policy",
            danger,
            move || {
                let c2 = cfg.clone();
                let s2 = spec.clone();
                run_async_save(&ctx_go, None, move || update_security_spec(&c2, &s2));
            },
            || {},
        );
    });

    let ctx_ak = ctx.clone();
    connect_clicked(add_key_btn, move || {
        let (cfg, key) = {
            let st = ctx_ak.state.borrow();
            (st.cfg.clone(), get_editable_text(st.security.new_key_entry))
        };
        run_async_save(&ctx_ak, Some(key_entry), move || add_ssh_key(&cfg, &key));
    });

    let ctx_pw = ctx.clone();
    connect_clicked(pw_btn, move || {
        let (cfg, u, p1, p2) = {
            let st = ctx_pw.state.borrow();
            (
                st.cfg.clone(),
                get_editable_text(st.security.pw_user_entry),
                get_editable_text(st.security.pw1_entry),
                get_editable_text(st.security.pw2_entry),
            )
        };
        run_async_action(
            &ctx_pw,
            "Hashing and writing persistent password (0600)...",
            None,
            true,
            vec![pw1_e, pw2_e],
            move || update_user_password(&cfg, &u, &p1, &p2),
        );
    });

    add_stack_page(stack, sw, "security", "Security & SSH");
}

pub(super) fn refresh_security(ctx: &UiContext) {
    let (
        cfg,
        hard_dd,
        fw_sw,
        tcp_e,
        udp_e,
        apparmor_sw,
        usb_sw,
        fido2_sw,
        ssh_sw,
        ssh_port_spin,
        pw_sw,
        banner,
        keys_box,
        pw_user_e,
    ) = {
        let st = ctx.state.borrow();
        (
            st.cfg.clone(),
            st.security.hardening_dd,
            st.security.fw_sw,
            st.security.tcp_ports_entry,
            st.security.udp_ports_entry,
            st.security.apparmor_sw,
            st.security.usbguard_sw,
            st.security.fido2_sw,
            st.security.ssh_sw,
            st.security.ssh_port_spin,
            st.security.pw_auth_sw,
            st.security.lockout_banner,
            st.security.keys_box,
            st.security.pw_user_entry,
        )
    };
    let doc = load_or_default_manifest(&cfg);
    let ss = get_security_status(&doc);
    if let Some(idx) = hardening_levels().iter().position(|&h| h == ss.hardening) {
        dropdown_set_selected(hard_dd, idx);
    }
    switch_set(fw_sw, ss.firewall);
    set_editable_text(tcp_e, &ss.allowed_tcp_ports.join(", "));
    set_editable_text(udp_e, &ss.allowed_udp_ports.join(", "));
    switch_set(apparmor_sw, ss.apparmor);
    switch_set(usb_sw, ss.usb_guard);
    switch_set(fido2_sw, ss.fido2);
    switch_set(ssh_sw, ss.ssh_enable);
    spin_set_val(ssh_port_spin, ss.ssh_port as f64);
    switch_set(pw_sw, ss.password_authentication);
    set_visible(
        banner,
        ss.ssh_enable && !ss.password_authentication && ss.authorized_keys.is_empty() && !has_extra_user_ssh_keys(&doc),
    );

    if get_editable_text(pw_user_e).trim().is_empty() {
        let def_u = doc.get("username").and_then(|v| v.as_str()).unwrap_or("user");
        set_editable_text(pw_user_e, def_u);
    }

    clear_box(keys_box);
    if ss.authorized_keys.is_empty() {
        box_append(
            keys_box,
            empty_state_box(
                "dialog-password-symbolic",
                "No Authorized SSH Keys",
                "Add an ssh-ed25519 or RSA public key above before disabling password auth.",
            ),
        );
    } else {
        for key in ss.authorized_keys {
            let row = list_row_box();
            let lbl = label_single_line(&key);
            add_css(lbl, "strata-mono");
            unsafe { gtk_label_set_ellipsize(lbl, PANGO_ELLIPSIZE_END) };
            set_expand(lbl, true, false);
            let rm_btn = danger_button_new("Remove");
            let c = cfg.clone();
            let ctx_r = ctx.clone();
            connect_clicked(rm_btn, move || {
                let c2 = c.clone();
                let k2 = key.clone();
                run_async_save(&ctx_r, None, move || remove_ssh_key(&c2, &k2));
            });
            box_append(row, lbl);
            box_append(row, rm_btn);
            box_append(keys_box, row);
        }
    }
}
