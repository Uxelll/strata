//! Workspace 13: Guided 6-Step Graphical System Installer (`installer`).

use super::design_system::{
    badge, btn, callout, checkbox, code_pill, empty_state, eyebrow, inset_box, kv_row, list_row,
    loading_state, metric_tile, page_header, panel, progress_bar, section_header, separator,
    split_two_col, toggle_switch, BadgeTone, BtnVariant,
};
use super::state::{ConfirmAction, PathTarget};
use super::StrataApp;
use crate::contract::{dns_modes, palettes, profiles};
use crate::installer::{stage_dry_run_install, InstallerWizardState, PreflightReport};
use crate::state::profile_detail_for;
use crate::theme::{get_theme, hex_color};
use crate::ProgressEvent;
use gpui::{div, prelude::*, px, AnyElement, App, Context, Window};
use std::path::{Path, PathBuf};
use std::time::Instant;

const WIZARD_STEPS: &[&str] = &[
    "1 · Welcome & Hardware",
    "2 · Disk & Partitions",
    "3 · Identity & Region",
    "4 · Profile & Theme",
    "5 · Review & Confirm",
    "6 · Install & Complete",
];

impl StrataApp {
    pub(super) fn apply_preflight_report(&mut self, pf: &PreflightReport, cx: &mut Context<Self>) {
        if !self.installer.preseed_imported {
            self.installer.gpus_cache = pf.gpus.clone();
            self.installer.prime_cache = pf.prime.clone();
            if let Some(elig) = pf.disks.iter().find(|d| d.eligible()) {
                let dp = elig.path.clone();
                self.installer.disk.update(cx, |i, cx| i.set_text(dp, cx));
            }
            if pf.has_battery {
                self.installer.profile = "laptop".into();
            }
        }
        self.installer.preflight = Some(pf.clone());
        cx.notify();
    }

    pub(super) fn import_preseed_from_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        match InstallerWizardState::from_preseed_file(path) {
            Ok((loaded, warns)) => {
                self.installer.pw_hash_cache = loaded.password_hash.clone();
                self.installer.gpus_cache = loaded.gpus.clone();
                self.installer.prime_cache = loaded.prime.clone();
                self.installer.preseed_imported = true;
                self.installer.profile = loaded.profile.clone();
                self.installer.palette = loaded.palette.clone();
                self.installer.encryption = loaded.encryption;
                self.installer.use_login_pw_luks = loaded.use_login_pw_for_luks;
                self.installer.dns = loaded.dns_mode.clone();

                self.installer.disk.update(cx, |i, cx| i.set_text(loaded.disk, cx));
                self.installer.hostname.update(cx, |i, cx| i.set_text(loaded.hostname, cx));
                self.installer.username.update(cx, |i, cx| i.set_text(loaded.username, cx));
                self.installer.pw1.update(cx, |i, cx| i.set_text(loaded.password, cx));
                self.installer.pw2.update(cx, |i, cx| i.set_text(loaded.password_confirm, cx));
                self.installer.luks_pw1.update(cx, |i, cx| i.set_text(loaded.luks_password, cx));
                self.installer.luks_pw2.update(cx, |i, cx| i.set_text(loaded.luks_password_confirm, cx));
                self.installer.locale.update(cx, |i, cx| i.set_text(loaded.locale, cx));
                self.installer.keyboard.update(cx, |i, cx| i.set_text(loaded.keyboard_layout, cx));
                self.installer.timezone.update(cx, |i, cx| i.set_text(loaded.timezone, cx));

                let msg = if warns.is_empty() {
                    format!("Imported preseed configuration from {}", path.display())
                } else {
                    format!("Imported {} (Warning: {})", path.display(), warns.join("; "))
                };
                self.installer.current_step = 4;
                self.set_status(true, msg, cx);
            }
            Err(errs) => self.set_status(false, errs.join("\n"), cx),
        }
    }

    pub(super) fn read_installer_wizard_state(&self, cx: &App) -> InstallerWizardState {
        InstallerWizardState {
            disk: self.installer.disk.read(cx).text().to_string(),
            hostname: self.installer.hostname.read(cx).text().to_string(),
            username: self.installer.username.read(cx).text().to_string(),
            password: self.installer.pw1.read(cx).text().to_string(),
            password_confirm: self.installer.pw2.read(cx).text().to_string(),
            password_hash: self.installer.pw_hash_cache.clone(),
            profile: self.installer.profile.clone(),
            palette: self.installer.palette.clone(),
            encryption: self.installer.encryption,
            use_login_pw_for_luks: self.installer.use_login_pw_luks,
            luks_password: self.installer.luks_pw1.read(cx).text().to_string(),
            luks_password_confirm: self.installer.luks_pw2.read(cx).text().to_string(),
            locale: self.installer.locale.read(cx).text().to_string(),
            keyboard_layout: self.installer.keyboard.read(cx).text().to_string(),
            timezone: self.installer.timezone.read(cx).text().to_string(),
            dns_mode: self.installer.dns.clone(),
            gpus: self.installer.gpus_cache.clone(),
            prime: self.installer.prime_cache.clone(),
            target_root: PathBuf::from(self.installer.target_root.read(cx).text()),
        }
    }

    pub(super) fn prepare_installer_job(&mut self, headline: &str) {
        self.installer.current_step = 5;
        self.installer.job_active = true;
        self.installer.job_started = Some(Instant::now());
        self.installer.job_elapsed_secs = Some(0.0);
        self.installer.job_ok = None;
        self.installer.job_percent = 3;
        self.installer.job_phase = headline.to_string();
        self.installer.job_detail = "Starting privileged backend worker...".into();
        self.installer.job_summary.clear();
        self.installer.job_log_lines.clear();
    }

    pub(super) fn on_installer_progress_ev(&mut self, ev: &ProgressEvent) {
        self.installer.job_percent = ev.percent.min(100);
        self.installer.job_phase = ev.phase.clone();
        self.installer.job_detail = ev.detail.clone();
        if let Some(t0) = self.installer.job_started {
            self.installer.job_elapsed_secs = Some(t0.elapsed().as_secs_f64());
        }
        if let Some(ref line) = ev.log_line {
            if self.installer.job_log_lines.len() >= 800 {
                self.installer.job_log_lines.remove(0);
            }
            self.installer.job_log_lines.push(line.clone());
        }
    }

    pub(super) fn on_installer_finished_ev(&mut self, ok: bool, summary: &str) {
        self.installer.job_active = false;
        if let Some(t0) = self.installer.job_started.take() {
            self.installer.job_elapsed_secs = Some(t0.elapsed().as_secs_f64());
        }
        self.installer.job_ok = Some(ok);
        if ok {
            self.installer.job_percent = 100;
            self.installer.job_phase = "Installation Completed Successfully".into();
        } else {
            self.installer.job_phase = "Installation Interrupted / Failed".into();
        }
        self.installer.job_detail = summary.to_string();
        self.installer.job_summary = summary.to_string();
    }

    pub(super) fn render_page_installer(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;

        let hdr_btns = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .child(
                btn("in-rescan", "Re-Scan Hardware", BtnVariant::Tonal, self.installer.loading, &t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.installer.preseed_imported = false;
                        this.trigger_async_preflight(
                            Some("Re-scanned system hardware and block devices."),
                            cx,
                        );
                    })),
            )
            .child(
                btn("in-imp", "Import Preseed...", BtnVariant::Tonal, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.prompt_open_path(
                            "Import StrataOS Preseed JSON",
                            PathTarget::ImportPreseed,
                            cx,
                        );
                    }),
                ),
            )
            .child(
                btn("in-rep", "Repair Existing Target", BtnVariant::Secondary, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        let root = PathBuf::from(this.installer.target_root.read(cx).text());
                        let msg = format!(
                            "Repair machine-id and re-run nixos-install bootloader setup on '{}'?",
                            root.display()
                        );
                        this.open_confirm(
                            "Confirm Target Repair",
                            msg,
                            None,
                            "Repair Target",
                            false,
                            ConfirmAction::RepairTarget { target_root: root },
                            cx,
                        );
                    }),
                ),
            )
            .into_any_element();

        let stepper = panel(&t).p(px(10.0)).child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.0))
                .children(WIZARD_STEPS.iter().enumerate().map(|(ix, &lbl)| {
                    let cur = self.installer.current_step;
                    let variant = if ix == cur {
                        BtnVariant::ChipActive
                    } else if ix < cur {
                        BtnVariant::Tonal
                    } else {
                        BtnVariant::ChipIdle
                    };
                    let locked = self.installer.job_active && ix != 5;
                    btn(format!("in-step-{}", ix), lbl, variant, locked, &t).on_click(
                        cx.listener(move |this, _, _, cx| {
                            if !(this.installer.job_active && ix != 5) {
                                this.installer.current_step = ix;
                                cx.notify();
                            }
                        }),
                    )
                })),
        );

        let step_body: AnyElement = match self.installer.current_step {
            0 => self.render_installer_step1(cx),
            1 => self.render_installer_step2(cx),
            2 => self.render_installer_step3(cx),
            3 => self.render_installer_step4(cx),
            4 => self.render_installer_step5(cx),
            _ => self.render_installer_step6(cx),
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "StrataOS 2.0 System Installer",
                "Guided zero-IFD installation with hardware preflight, live-media erasure guards, LUKS2 + Btrfs subvolumes, and atomic staging.",
                Some(hdr_btns),
                &t,
            ))
            .child(stepper)
            .child(step_body)
            .into_any_element()
    }

    fn render_installer_step1(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let welcome_hero = inset_box(&t)
            .child(eyebrow("WELCOME TO STRATAOS 2.0", &t))
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(t.fg)
                    .child("Stateless, Reproducible NixOS on Ephemeral Root & Btrfs"),
            )
            .child(div().text_size(px(12.0)).text_color(t.fg_muted).child(
                "This guided installer probes your CPU, memory, PCI GPUs, firmware mode, network, and block storage, then deploys an atomic NixOS system with tmpfs /, encrypted or unencrypted Btrfs (/nix, /persist, /persist/.snapshots), and automatic recovery tooling.",
            ));

        let hw_panel = if let Some(ref pf) = self.installer.preflight {
            let gpu_main = if pf.gpu_details.is_empty() {
                "Framebuffer".to_string()
            } else {
                pf.gpu_details
                    .iter()
                    .map(|g| format!("{} ({})", g.vendor, g.driver))
                    .collect::<Vec<_>>()
                    .join(" · ")
            };
            let elig_n = pf.disks.iter().filter(|d| d.eligible()).count();
            let tiles = div()
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(10.0))
                .child(metric_tile("PROCESSOR", format!("{} cores · {}", pf.cpu_count, pf.cpu_uarch), pf.cpu_model.clone(), BadgeTone::Ok, &t))
                .child(metric_tile("MEMORY & GUARD", format!("{} GiB RAM", pf.memory_gib), pf.resource_profile.summary.clone(), if pf.resource_profile.low_memory_mode { BadgeTone::Warn } else { BadgeTone::Ok }, &t))
                .child(metric_tile("FIRMWARE", if pf.uefi_booted { "UEFI" } else { "Legacy BIOS" }, if pf.uefi_booted { "systemd-boot supported" } else { "UEFI recommended" }, if pf.uefi_booted { BadgeTone::Ok } else { BadgeTone::Warn }, &t))
                .child(metric_tile("GRAPHICS", gpu_main, if pf.prime.is_some() { "Hybrid PRIME ready" } else { "Single/Unified GPU" }, BadgeTone::Ok, &t))
                .child(metric_tile("STORAGE", format!("{} eligible disk(s)", elig_n), format!("{} total · {}ms", pf.disks.len(), pf.preflight_ms), if elig_n > 0 { BadgeTone::Ok } else { BadgeTone::Warn }, &t));

            let net_det = if pf.network_online {
                let det: Vec<String> = pf
                    .network_details
                    .iter()
                    .map(|n| match n.speed_mbps {
                        Some(sp) => format!("{} ({}, {} Mb/s)", n.name, n.kind, sp),
                        None => format!("{} ({}, {})", n.name, n.kind, n.operstate),
                    })
                    .collect();
                format!("Online · {}", det.join(", "))
            } else {
                "Offline / no active interface (online cache recommended)".into()
            };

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
                ("Network", if pf.network_online { "ok" } else { "warn" }, net_det),
                (
                    "Source Flake",
                    if pf.flake_found { "ok" } else { "fail" },
                    format!("{} ({})", pf.flake_dir, if pf.flake_found { "verified" } else { "missing flake.nix" }),
                ),
                (
                    "Environment",
                    "ok",
                    format!(
                        "{} · {} · Swap {} MiB",
                        if pf.is_live_cd { "LiveCD Mode" } else { "Installed Host" },
                        if pf.has_battery { "Battery" } else { "AC Power" },
                        pf.swap_mib
                    ),
                ),
            ];

            panel(&t)
                .child(section_header(
                    "Hardware & System Compatibility Readiness",
                    Some("Measured from kernel sysfs/procfs off the UI thread"),
                    None,
                    &t,
                ))
                .child(tiles)
                .children(rows.into_iter().map(|(k, st, val)| {
                    list_row(&t).child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(badge(st.to_ascii_uppercase(), BadgeTone::from_status(st), &t))
                            .child(div().w(px(100.0)).text_size(px(12.0)).font_weight(gpui::FontWeight::BOLD).text_color(t.fg).child(k))
                            .child(div().flex_1().text_size(px(12.0)).text_color(t.fg_muted).child(val)),
                    )
                }))
        } else {
            panel(&t)
                .child(section_header("Hardware & System Compatibility Readiness", None, None, &t))
                .child(loading_state("Scanning hardware, PCI devices, firmware, and privileges...", &t))
        };

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(welcome_hero)
            .child(hw_panel)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .child(
                        btn("in-s1-next", "Continue to Disk & Partitions →", BtnVariant::Primary, false, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.installer.current_step = 1;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_installer_step2(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let disks_body: AnyElement = match &self.installer.preflight {
            Some(pf) if !pf.disks.is_empty() => div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(pf.disks.iter().enumerate().map(|(ix, d)| {
                    let bdg = if d.is_live_media {
                        badge("PROTECTED", BadgeTone::Warn, &t)
                    } else if d.read_only {
                        badge("READ-ONLY", BadgeTone::Warn, &t)
                    } else {
                        badge("AVAILABLE", BadgeTone::Ok, &t)
                    };
                    let parts = if d.partitions.is_empty() {
                        "unpartitioned".into()
                    } else {
                        d.partitions.join(", ")
                    };
                    let dpath = d.path.clone();
                    let elig = d.eligible();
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
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(code_pill(d.path.clone(), &t))
                                        .child(bdg)
                                        .when(d.removable, |d| d.child(code_pill("REMOVABLE", &t))),
                                )
                                .child(div().text_size(px(12.0)).text_color(t.fg).child(format!(
                                    "{} · {} ({})",
                                    d.size_gib, d.model, d.transport
                                )))
                                .child(div().text_size(px(11.0)).text_color(t.fg_muted).child(format!("Partitions: {}", parts))),
                        )
                        .child(
                            btn(format!("in-dsel-{}", ix), "Select Target", BtnVariant::Tonal, !elig, &t)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.installer.disk.update(cx, |i, cx| i.set_text(dpath.clone(), cx));
                                    cx.notify();
                                })),
                        )
                }))
                .into_any_element(),
            Some(_) => empty_state(
                "No Block Storage Devices Detected",
                "No eligible block devices were found under /sys/block.",
                &t,
            )
            .into_any_element(),
            None => loading_state("Enumerating /sys/block storage devices...", &t).into_any_element(),
        };

        let disks_panel = panel(&t)
            .child(section_header(
                "Target Whole-Disk Block Device",
                Some("Live/mounted disks are automatically locked against accidental erasure"),
                None,
                &t,
            ))
            .child(disks_body);

        let disk_str = self.installer.disk.read(cx).text().trim().to_string();
        let part_bar = div()
            .w_full()
            .p(px(5.0))
            .rounded(px(6.0))
            .bg(t.inset_bg)
            .border_1()
            .border_color(t.hairline_strong)
            .flex()
            .flex_row()
            .gap(px(6.0))
            .child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .bg(t.primary_soft)
                    .border_1()
                    .border_color(t.part_esp)
                    .text_size(px(11.5))
                    .text_color(t.fg)
                    .child("ESP · 1 GiB FAT32 (/boot)"),
            )
            .when(self.installer.encryption, |d| {
                d.child(
                    div()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(4.0))
                        .bg(t.warn_bg)
                        .border_1()
                        .border_dashed()
                        .border_color(t.part_luks)
                        .text_size(px(11.5))
                        .text_color(t.fg)
                        .child("LUKS2 (cryptstrata · Argon2id)"),
                )
            })
            .child(
                div()
                    .flex_1()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .bg(t.ok_bg)
                    .border_1()
                    .border_color(t.part_btrfs)
                    .text_size(px(11.5))
                    .text_color(t.fg)
                    .child("Btrfs zstd:1 · @nix · @persist · @persist/.snapshots (Remainder)"),
            );

        let show_ded_luks = self.installer.encryption && !self.installer.use_login_pw_luks;
        let part_panel = panel(&t)
            .child(section_header(
                "Partition & Filesystem Architecture",
                Some("Live visual preview of the Disko GPT layout created on the selected target disk"),
                None,
                &t,
            ))
            .child(part_bar)
            .child(div().text_size(px(11.5)).text_color(t.fg_muted).child(format!(
                "Target Disk: {}   |   Root `/`: Ephemeral tmpfs   |   Swap: Zram zstd",
                if disk_str.is_empty() { "(none selected)" } else { &disk_str }
            )))
            .child(split_two_col(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(kv_row("Selected Target Disk", self.installer.disk.clone().into_any_element(), &t))
                    .child(kv_row("Target Mount Root", self.installer.target_root.clone().into_any_element(), &t))
                    .child(div().text_size(px(11.5)).text_color(t.fg_muted).child(
                        "Full installation requires whole-disk paths cleanly erased at '/mnt'. Non-/mnt paths are for dry-run staging or repair.",
                    ))
                    .into_any_element(),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(kv_row(
                        "LUKS2 Full-Disk Encryption",
                        toggle_switch("in-enc-sw", self.installer.encryption, &t, cx.listener(|this, _, _, cx| {
                            this.installer.encryption = !this.installer.encryption;
                            cx.notify();
                        }))
                        .into_any_element(),
                        &t,
                    ))
                    .child(checkbox(
                        "in-luks-same",
                        self.installer.use_login_pw_luks,
                        "Use primary login password as LUKS2 boot passphrase",
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.installer.use_login_pw_luks = !this.installer.use_login_pw_luks;
                            cx.notify();
                        }),
                    ))
                    .when(show_ded_luks, |d| {
                        d.child(kv_row("Dedicated LUKS Passphrase", self.installer.luks_pw1.clone().into_any_element(), &t))
                            .child(kv_row("Confirm LUKS Passphrase", self.installer.luks_pw2.clone().into_any_element(), &t))
                    })
                    .into_any_element(),
            ));

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(disks_panel)
            .child(part_panel)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .child(btn("in-s2-back", "← Back", BtnVariant::Tonal, false, &t).on_click(cx.listener(|this, _, _, cx| {
                        this.installer.current_step = 0;
                        cx.notify();
                    })))
                    .child(btn("in-s2-next", "Continue to Identity & Region →", BtnVariant::Primary, false, &t).on_click(cx.listener(|this, _, _, cx| {
                        this.installer.current_step = 2;
                        cx.notify();
                    }))),
            )
            .into_any_element()
    }

    fn render_installer_step3(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let p1 = self.installer.pw1.read(cx).text();
        let p2 = self.installer.pw2.read(cx).text();
        let (match_txt, match_tone) = if p1.is_empty() && !self.installer.pw_hash_cache.is_empty() {
            ("Using loaded preseed passwordHash.", BadgeTone::Ok)
        } else if p1.is_empty() {
            ("Password required to avoid account lockout.", BadgeTone::Warn)
        } else if p2.is_empty() {
            ("Confirm password in the field above.", BadgeTone::Muted)
        } else if p1 == p2 {
            ("Passwords match ✓ (will hash with yescrypt)", BadgeTone::Ok)
        } else {
            ("Passwords do NOT match", BadgeTone::Err)
        };

        let id_panel = panel(&t)
            .child(section_header(
                "Host Identity & Primary Account",
                Some("Credentials are hashed with yescrypt and stored isolated in /persist/secrets (mode 0600)"),
                None,
                &t,
            ))
            .child(kv_row("System Hostname", self.installer.hostname.clone().into_any_element(), &t))
            .child(kv_row("Primary Username", self.installer.username.clone().into_any_element(), &t))
            .child(kv_row("Login Password", self.installer.pw1.clone().into_any_element(), &t))
            .child(kv_row("Confirm Password", self.installer.pw2.clone().into_any_element(), &t))
            .child(kv_row("Password Check", badge(match_txt, match_tone, &t).into_any_element(), &t));

        let dns_sel = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(5.0))
            .children(dns_modes().iter().map(|&dm| {
                let active = self.installer.dns == dm;
                let dv = dm.to_string();
                btn(
                    format!("in-dns-{}", dm),
                    dm,
                    if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle },
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.installer.dns = dv.clone();
                    cx.notify();
                }))
            }))
            .into_any_element();

        let reg_panel = panel(&t)
            .child(section_header(
                "Regional & DNS Policy",
                Some("Timezone, locale, XKB keymap, and systemd-resolved policy"),
                None,
                &t,
            ))
            .child(kv_row("Locale", self.installer.locale.clone().into_any_element(), &t))
            .child(kv_row("Keyboard Layout", self.installer.keyboard.clone().into_any_element(), &t))
            .child(kv_row("Timezone (IANA)", self.installer.timezone.clone().into_any_element(), &t))
            .child(kv_row("DNS Policy", dns_sel, &t));

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(split_two_col(id_panel.into_any_element(), reg_panel.into_any_element()))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .child(btn("in-s3-back", "← Back", BtnVariant::Tonal, false, &t).on_click(cx.listener(|this, _, _, cx| {
                        this.installer.current_step = 1;
                        cx.notify();
                    })))
                    .child(btn("in-s3-next", "Continue to Profile & Theme →", BtnVariant::Primary, false, &t).on_click(cx.listener(|this, _, _, cx| {
                        this.installer.current_step = 3;
                        cx.notify();
                    }))),
            )
            .into_any_element()
    }

    fn render_installer_step4(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let detail = profile_detail_for(&self.installer.profile, &self.installer.profile);
        let gpu_line = if self.installer.gpus_cache.is_empty() {
            "GPUs: framebuffer / none detected yet".to_string()
        } else {
            format!(
                "Detected GPUs: {}{}",
                self.installer.gpus_cache.join(" + "),
                if self.installer.prime_cache.is_some() {
                    " (Hybrid PRIME auto-configured)"
                } else {
                    ""
                }
            )
        };
        let th = get_theme(&self.installer.palette);

        let prof_col = div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.0))
                    .children(profiles().iter().map(|&p| {
                        let active = self.installer.profile == p;
                        let pv = p.to_string();
                        btn(
                            format!("in-pr-{}", p),
                            p,
                            if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.installer.profile = pv.clone();
                            cx.notify();
                        }))
                    })),
            )
            .child(
                inset_box(&t)
                    .child(eyebrow(format!("PROFILE · {}", detail.title.to_ascii_uppercase()), &t))
                    .child(div().text_size(px(12.0)).text_color(t.fg).child(detail.summary))
                    .child(div().text_size(px(11.5)).text_color(t.fg_muted).child(format!(
                        "Desktop: {} · Scheduler: {} · Power: {} · Persist Tier: {}",
                        if detail.desktop_enabled { "KDE Plasma 6" } else { "Headless" },
                        detail.scheduler,
                        detail.power_policy,
                        detail.recommended_persistence
                    )))
                    .child(div().text_size(px(11.5)).text_color(t.fg_muted).child(gpu_line)),
            );

        let pal_col = div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.0))
                    .children(palettes().iter().map(|&p| {
                        let active = self.installer.palette == p;
                        let pv = p.to_string();
                        btn(
                            format!("in-pa-{}", p),
                            p,
                            if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.installer.palette = pv.clone();
                            cx.notify();
                        }))
                    })),
            )
            .child(
                inset_box(&t)
                    .child(eyebrow(
                        format!("{} · {} · WCAG {}", th.name, th.mode.to_ascii_uppercase(), th.contrast),
                        &t,
                    ))
                    .child(div().text_size(px(12.0)).text_color(t.fg_muted).child(th.description))
                    .child(
                        div()
                            .w_full()
                            .h(px(20.0))
                            .rounded(px(5.0))
                            .overflow_hidden()
                            .flex()
                            .flex_row()
                            .border_1()
                            .border_color(t.hairline_strong)
                            .child(div().flex_1().bg(hex_color(th.bg0)))
                            .child(div().flex_1().bg(hex_color(th.surface)))
                            .child(div().flex_1().bg(hex_color(th.primary)))
                            .child(div().flex_1().bg(hex_color(th.fg0))),
                    ),
            );

        let prof_panel = panel(&t)
            .child(section_header(
                "System Role Profile & Design Palette",
                Some("Controls desktop footprint, sched_ext BPF scheduler, power governor, persistence tier & WCAG AAA theme"),
                None,
                &t,
            ))
            .child(split_two_col(prof_col.into_any_element(), pal_col.into_any_element()));

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(prof_panel)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .child(btn("in-s4-back", "← Back", BtnVariant::Tonal, false, &t).on_click(cx.listener(|this, _, _, cx| {
                        this.installer.current_step = 2;
                        cx.notify();
                    })))
                    .child(btn("in-s4-next", "Continue to Review & Confirm →", BtnVariant::Primary, false, &t).on_click(cx.listener(|this, _, _, cx| {
                        this.installer.current_step = 4;
                        cx.notify();
                    }))),
            )
            .into_any_element()
    }

    fn render_installer_step5(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let wiz = self.read_installer_wizard_state(cx);
        let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
        let val_res = wiz.validate(&mounts, !self.cfg.dry_run.value);

        let val_block = match val_res {
            Ok(()) => callout(
                BadgeTone::Ok,
                "✓ Pre-flight Validation Passed",
                "Configuration and target parameters passed Schema v2 checks and are ready.",
                None,
                &t,
            ),
            Err(errs) => callout(
                BadgeTone::Err,
                "Fix Required Before Installation",
                errs.into_iter().map(|e| format!("• {}", e)).collect::<Vec<_>>().join("\n"),
                None,
                &t,
            ),
        };

        let summary_rows = [
            ("Target Disk", wiz.disk.clone()),
            ("Target Mount Root", wiz.target_root.display().to_string()),
            (
                "LUKS2 Encryption",
                if wiz.encryption {
                    if wiz.use_login_pw_for_luks {
                        "Enabled (using primary login password)".into()
                    } else {
                        "Enabled (dedicated passphrase)".into()
                    }
                } else {
                    "Disabled (plain Btrfs GPT)".into()
                },
            ),
            ("Hostname / User", format!("{} / {}", wiz.hostname, wiz.username)),
            (
                "Locale / Keymap / TZ",
                format!("{} · {} · {}", wiz.locale, wiz.keyboard_layout, wiz.timezone),
            ),
            ("Role Profile / Palette", format!("{} · {}", wiz.profile, wiz.palette)),
            ("DNS Policy", wiz.dns_mode.clone()),
            (
                "GPU & PRIME",
                if wiz.gpus.is_empty() {
                    "Auto / Framebuffer".into()
                } else {
                    format!(
                        "{}{}",
                        wiz.gpus.join(" + "),
                        if wiz.prime.is_some() { " (Hybrid PRIME)" } else { "" }
                    )
                },
            ),
        ];

        let rev_panel = panel(&t)
            .child(section_header(
                "Installation Plan Review & Safety Validation",
                Some("Verify all target disks, credentials, and Schema v2 settings before partitioning"),
                Some(
                    btn("in-exp", "Export Preseed...", BtnVariant::Tonal, false, &t).on_click(
                        cx.listener(|this, _, _, cx| {
                            let wiz = this.read_installer_wizard_state(cx);
                            let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
                            if let Err(errs) = wiz.validate(&mounts, false) {
                                this.set_status(false, errs.join("\n"), cx);
                                return;
                            }
                            this.prompt_save_path(
                                "Export Schema v2 Preseed JSON",
                                "strata-preseed.json",
                                PathTarget::ExportPreseed,
                                cx,
                            );
                        }),
                    )
                    .into_any_element(),
                ),
                &t,
            ))
            .child(val_block)
            .children(
                summary_rows
                    .into_iter()
                    .map(|(k, v)| kv_row(k, code_pill(v, &t).into_any_element(), &t)),
            )
            .child(separator(&t))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.0))
                            .child(btn("in-s5-back", "← Back", BtnVariant::Tonal, false, &t).on_click(cx.listener(|this, _, _, cx| {
                                this.installer.current_step = 3;
                                cx.notify();
                            })))
                            .child(btn("in-dry-stage", "Validate & Dry-Run Stage", BtnVariant::Tonal, false, &t).on_click(cx.listener(|this, _, _, cx| {
                                let wiz = this.read_installer_wizard_state(cx);
                                let cfg = this.cfg.clone();
                                this.run_action(
                                    "Validating & staging dry-run installation plan...",
                                    None,
                                    false,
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
                                    cx,
                                );
                            }))),
                    )
                    .child(
                        btn("in-go-install", "Erase Disk & Install StrataOS →", BtnVariant::Danger, false, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let wiz = this.read_installer_wizard_state(cx);
                                let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
                                if let Err(errs) = wiz.validate(&mounts, !this.cfg.dry_run.value) {
                                    this.set_status(false, errs.join("\n"), cx);
                                    return;
                                }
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
                                    this.cfg.dry_run.value
                                );
                                this.open_confirm(
                                    "Confirm StrataOS Installation",
                                    format!("DESTRUCTIVE OPERATION: Format and ERASE ALL DATA on {} and install StrataOS 2.0?", wiz.disk),
                                    Some(plan_detail),
                                    "Erase Disk & Install StrataOS",
                                    true,
                                    ConfirmAction::ExecuteInstall { wiz },
                                    cx,
                                );
                            })),
                    ),
            );

        rev_panel.into_any_element()
    }

    fn render_installer_step6(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let pct = self.installer.job_percent.min(100);
        let elapsed_str = match self.installer.job_elapsed_secs {
            Some(s) if self.installer.job_ok.is_some() => format!("Total Elapsed: {:.1}s", s),
            Some(s) => format!("Elapsed: {}s", s.floor() as u64),
            None => "Elapsed: 0s".into(),
        };

        let stages = [
            ("1 · Preflight, Flake Staging & Zram Guard", 0usize, 14usize),
            ("2 · Disko GPT / LUKS2 / Btrfs Partitioning", 15, 44),
            ("3 · 0600 Secrets, Machine-ID & Hardware Config", 45, 59),
            ("4 · NixOS Closure & Bootloader Installation", 60, 99),
            ("5 · Verification & Finalization", 100, 100),
        ];
        let failed = self.installer.job_ok == Some(false);
        let succeeded = self.installer.job_ok == Some(true);

        let mut prog_panel = panel(&t)
            .child(section_header(
                "Installation Execution & Live Progress",
                Some("Partitioning, secret/machine-id setup, hardware-config, and NixOS closure installation"),
                Some(code_pill(elapsed_str, &t).into_any_element()),
                &t,
            ))
            .child(div().text_size(px(14.0)).font_weight(gpui::FontWeight::BOLD).text_color(t.fg).child(self.installer.job_phase.clone()))
            .child(div().text_size(px(12.0)).text_color(t.fg_muted).child(self.installer.job_detail.clone()))
            .child(progress_bar((pct as f32) / 100.0, None, &t))
            .children(stages.into_iter().map(|(title, start_p, end_p)| {
                let (b_txt, tone) = if pct >= 100 || pct > end_p {
                    ("DONE", BadgeTone::Ok)
                } else if pct >= start_p {
                    if failed {
                        ("FAILED", BadgeTone::Err)
                    } else if self.installer.job_active {
                        ("ACTIVE", BadgeTone::Info)
                    } else {
                        ("PENDING", BadgeTone::Muted)
                    }
                } else {
                    ("PENDING", BadgeTone::Muted)
                };
                list_row(&t).child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(badge(b_txt, tone, &t))
                        .child(div().text_size(px(12.5)).text_color(t.fg).child(title)),
                )
            }));

        if succeeded {
            prog_panel = prog_panel.child(callout(
                BadgeTone::Ok,
                "StrataOS 2.0 Is Ready",
                format!(
                    "{}\n\n• Installation log saved to /mnt/persist/var/log/strata-install.log\n• Remove USB/ISO installation media before booting into your new system\n• After first boot, manage packages, Nix profiles, and snapshots in StrataOS Control Center",
                    self.installer.job_summary
                ),
                Some(
                    btn("in-reboot", "Reboot System", BtnVariant::Primary, false, &t).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.open_confirm(
                                "Reboot Into StrataOS 2.0",
                                "Reboot the machine now to start your installed StrataOS system?",
                                Some("Remember to remove installation media (USB / ISO) once shutdown begins.".into()),
                                "Reboot Now",
                                true,
                                ConfirmAction::RebootSystem,
                                cx,
                            );
                        }),
                    )
                    .into_any_element(),
                ),
                &t,
            ));
        }

        if failed {
            prog_panel = prog_panel.child(callout(
                BadgeTone::Err,
                "RECOVERY GUIDANCE",
                "If partitioning already completed, you can resume without reformatting using 'Repair Existing Target', or inspect the technical log below and return to Review.",
                Some(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(btn("in-fail-rev", "← Back to Review", BtnVariant::Tonal, false, &t).on_click(cx.listener(|this, _, _, cx| {
                            this.installer.current_step = 4;
                            cx.notify();
                        })))
                        .child(btn("in-fail-rep", "Repair Existing Target", BtnVariant::Primary, false, &t).on_click(cx.listener(|this, _, _, cx| {
                            let root = PathBuf::from(this.installer.target_root.read(cx).text());
                            this.open_confirm(
                                "Confirm Target Repair",
                                format!("Repair machine-id and re-run nixos-install bootloader setup on '{}'?", root.display()),
                                None,
                                "Repair Target",
                                false,
                                ConfirmAction::RepairTarget { target_root: root },
                                cx,
                            );
                        })))
                        .into_any_element(),
                ),
                &t,
            ));
        }

        prog_panel = prog_panel.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(12.5)).font_weight(gpui::FontWeight::BOLD).text_color(t.fg).child(
                            format!("Technical Installation Log ({} line(s))", self.installer.job_log_lines.len()),
                        ))
                        .child(
                            btn(
                                "in-tog-log",
                                if self.installer.show_tech_log { "Hide Log" } else { "Expand Log" },
                                BtnVariant::Tonal,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.installer.show_tech_log = !this.installer.show_tech_log;
                                cx.notify();
                            })),
                        ),
                )
                .when(self.installer.show_tech_log, |d| {
                    let tail: Vec<String> = self
                        .installer
                        .job_log_lines
                        .iter()
                        .rev()
                        .take(180)
                        .cloned()
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect();
                    d.child(
                        div()
                            .id("in-tech-log-scroll")
                            .h(px(220.0))
                            .overflow_y_scroll()
                            .p(px(10.0))
                            .rounded(px(6.0))
                            .bg(t.inset_bg)
                            .border_1()
                            .border_color(t.hairline)
                            .font_family("JetBrains Mono")
                            .text_size(px(11.0))
                            .text_color(t.fg)
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .children(tail.into_iter().map(|ln| div().child(ln))),
                    )
                }),
        );

        prog_panel.into_any_element()
    }
}
