//! Guided 6-Step Graphical System Installer (`installer`).

use super::design_system::{
    badge, btn, btn_click, callout, checkbox, code_pill, empty_state, eyebrow, inset_box, kv_row,
    list_row, loading_state, metric_tile, page_header, panel, panel_active, progress_bar,
    section_header, separator, split_two_col, toggle_switch, BadgeTone, BtnVariant,
};
use super::state::{ConfirmAction, PathTarget};
use super::StrataApp;
use crate::contract::{dns_modes, palettes, profiles};
use crate::installer::{stage_dry_run_install, InstallerWizardState, PreflightReport};
use crate::state::profile_detail_for;
use crate::theme::get_theme;
use crate::ProgressEvent;
use gpui::{div, prelude::*, px, AnyElement, App, Context, Window};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub(super) fn desktop_label(profile: &str, environment: &str) -> &'static str {
    match (profile, environment) {
        ("server", _) => "Headless Server",
        (_, "gnome") => "GNOME",
        _ => "KDE Plasma 6",
    }
}

const WIZARD_STEPS: &[(&str, &str, &str)] = &[
    ("Welcome", "Welcome to StrataOS", "Check your hardware before choosing a drive. You’ll review the plan before installation starts."),
    ("Drive", "Choose where to install", "The selected drive will be erased during installation. Back up anything you want to keep."),
    ("Account", "Set up your account", "Choose a login, password, keyboard layout and time zone."),
    ("Desktop", "Make it yours", "Choose a profile, desktop and color theme. The server profile runs without a desktop."),
    ("Review", "Check your choices", "Review the target drive and account. Use Edit to change a selection before continuing."),
    ("Install", "Installation status", "Follow the current operation or open the log for details."),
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
        self.installer.mounts_cache = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
        self.installer.preflight = Some(pf.clone());
        cx.notify();
    }

    pub(super) fn import_preseed_from_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        match InstallerWizardState::from_preseed_file(path) {
            Ok((loaded, warns)) => {
                self.installer.pw_hash_cache = loaded.password_hash.clone();
                self.installer.gpus_cache = loaded.gpus.clone();
                self.installer.prime_cache = loaded.prime.clone();
                self.installer.edition = loaded.edition.clone();
                self.installer.preseed_imported = true;
                self.installer.profile = loaded.profile.clone();
                self.installer.desktop_environment = loaded.desktop_environment.clone();
                self.installer.palette = loaded.palette.clone();
                self.installer.encryption = loaded.encryption;
                self.installer.use_login_pw_luks = loaded.use_login_pw_for_luks;
                self.installer.dns = loaded.dns_mode.clone();
                self.installer.network = loaded.network.clone();

                self.installer
                    .disk
                    .update(cx, |i, cx| i.set_text(loaded.disk, cx));
                self.installer
                    .hostname
                    .update(cx, |i, cx| i.set_text(loaded.hostname, cx));
                self.installer
                    .username
                    .update(cx, |i, cx| i.set_text(loaded.username, cx));
                self.installer
                    .pw1
                    .update(cx, |i, cx| i.set_text(loaded.password, cx));
                self.installer
                    .pw2
                    .update(cx, |i, cx| i.set_text(loaded.password_confirm, cx));
                self.installer
                    .luks_pw1
                    .update(cx, |i, cx| i.set_text(loaded.luks_password, cx));
                self.installer
                    .luks_pw2
                    .update(cx, |i, cx| i.set_text(loaded.luks_password_confirm, cx));
                self.installer
                    .locale
                    .update(cx, |i, cx| i.set_text(loaded.locale, cx));
                self.installer
                    .keyboard
                    .update(cx, |i, cx| i.set_text(loaded.keyboard_layout, cx));
                self.installer
                    .timezone
                    .update(cx, |i, cx| i.set_text(loaded.timezone, cx));

                let msg = if warns.is_empty() {
                    format!("Imported preseed configuration from {}", path.display())
                } else {
                    format!(
                        "Imported {} (Warning: {})",
                        path.display(),
                        warns.join("; ")
                    )
                };
                self.installer.current_step = 4;
                self.set_status(true, msg, cx);
            }
            Err(errs) => self.set_status(false, errs.join("\n"), cx),
        }
    }

    pub(super) fn read_installer_wizard_state(&self, cx: &App) -> InstallerWizardState {
        InstallerWizardState {
            edition: self.installer.edition.clone(),
            disk: self.installer.disk.read(cx).text().to_string(),
            hostname: self.installer.hostname.read(cx).text().to_string(),
            username: self.installer.username.read(cx).text().to_string(),
            password: self.installer.pw1.read(cx).text().to_string(),
            password_confirm: self.installer.pw2.read(cx).text().to_string(),
            password_hash: self.installer.pw_hash_cache.clone(),
            profile: self.installer.profile.clone(),
            desktop_environment: self.installer.desktop_environment.clone(),
            palette: self.installer.palette.clone(),
            encryption: self.installer.encryption,
            use_login_pw_for_luks: self.installer.use_login_pw_luks,
            luks_password: self.installer.luks_pw1.read(cx).text().to_string(),
            luks_password_confirm: self.installer.luks_pw2.read(cx).text().to_string(),
            locale: self.installer.locale.read(cx).text().to_string(),
            keyboard_layout: self.installer.keyboard.read(cx).text().to_string(),
            timezone: self.installer.timezone.read(cx).text().to_string(),
            dns_mode: self.installer.dns.clone(),
            network: self.installer.network.clone(),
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
        self.installer.job_detail = "Starting privileged installation worker...".into();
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
            if self.installer.job_log_lines.len() >= 1000 {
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
            self.installer.job_phase = "Installation complete".into();
        } else {
            self.installer.job_phase = "Installation did not finish".into();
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
            .child(btn_click(
                "in-rescan",
                "Rescan hardware",
                BtnVariant::Tonal,
                self.installer.loading || self.installer.job_active,
                &t,
                cx.listener(|this, _, _, cx| {
                    this.installer.preseed_imported = false;
                    this.trigger_async_preflight(
                        Some("Re-scanned system hardware and block devices."),
                        cx,
                    );
                }),
            ))
            .child(btn_click(
                "in-imp",
                "Load saved setup…",
                BtnVariant::Secondary,
                self.installer.job_active,
                &t,
                cx.listener(|this, _, _, cx| {
                    this.prompt_open_path(
                        "Import StrataOS Preseed JSON",
                        PathTarget::ImportPreseed,
                        cx,
                    );
                }),
            ))
            .child(btn_click(
                "in-rep",
                "Repair installation",
                BtnVariant::Secondary,
                self.installer.job_active,
                &t,
                cx.listener(|this, _, _, cx| {
                    let root = PathBuf::from(this.installer.target_root.read(cx).text());
                    let msg = format!(
                        "Resume installation by regenerating machine-id and re-running nixos-install bootloader setup on '{}'?",
                        root.display()
                    );
                    this.open_confirm(
                        "Confirm Target Repair",
                        msg,
                        Some("Does not reformat disks. Only use if partitioning already succeeded.".into()),
                        "Repair installation",
                        false,
                        ConfirmAction::RepairTarget { target_root: root },
                        cx,
                    );
                }),
            ))
            .into_any_element();

        let current = self.installer.current_step;
        let (_, title, hint) = WIZARD_STEPS[current];
        let stepper = div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap(px(8.0))
            .children(WIZARD_STEPS.iter().enumerate().map(|(ix, &(label, _, _))| {
                let active = ix == current;
                let variant = if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle };
                btn_click(
                    format!("in-step-{ix}"),
                    format!("{}  {label}", ix + 1),
                    variant,
                    self.installer.job_active && !active,
                    &t,
                    cx.listener(move |this, _, _, cx| {
                        this.installer.current_step = ix;
                        cx.notify();
                    }),
                )
                .flex_1()
                .min_w(px(115.0))
            }));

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
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(stepper)
            .child(page_header(title, hint, None, &t))
            .child(step_body)
            .child(self.details("setup-tools", "Installation tools and repair", hdr_btns, cx))
            .into_any_element()
    }

    fn render_installer_step1(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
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
                .min_w_0()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(10.0))
                .child(metric_tile(
                    "PROCESSOR",
                    format!("{} cores · {}", pf.cpu_count, pf.cpu_uarch),
                    pf.cpu_model.clone(),
                    BadgeTone::Ok,
                    &t,
                ))
                .child(metric_tile(
                    "MEMORY",
                    format!("{} GiB RAM", pf.memory_gib),
                    pf.resource_profile.summary.clone(),
                    if pf.resource_profile.low_memory_mode {
                        BadgeTone::Warn
                    } else {
                        BadgeTone::Ok
                    },
                    &t,
                ))
                .child(metric_tile(
                    "FIRMWARE",
                    if pf.uefi_booted {
                        "UEFI Ready"
                    } else {
                        "Legacy BIOS"
                    },
                    if pf.uefi_booted {
                        "systemd-boot supported"
                    } else {
                        "UEFI mode required"
                    },
                    if pf.uefi_booted {
                        BadgeTone::Ok
                    } else {
                        BadgeTone::Warn
                    },
                    &t,
                ))
                .child(metric_tile(
                    "GRAPHICS",
                    gpu_main,
                    if pf.prime.is_some() {
                        "Hybrid PRIME auto-detected"
                    } else {
                        "Single / unified GPU"
                    },
                    BadgeTone::Ok,
                    &t,
                ))
                .child(metric_tile(
                    "DRIVES",
                    format!("{} available", elig_n),
                    format!("{} detected in {}ms", pf.disks.len(), pf.preflight_ms),
                    if elig_n > 0 {
                        BadgeTone::Ok
                    } else {
                        BadgeTone::Warn
                    },
                    &t,
                ));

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
                "Offline — connect to Ethernet or Wi-Fi so packages can download from cache.nixos.org".into()
            };

            let rows = [
                (
                    "Privileges",
                    if pf.can_elevate { "ok" } else { "warn" },
                    if pf.is_root {
                        "Running as root (direct installation ready)".into()
                    } else if pf.has_passwordless_sudo {
                        "Administrator access is available through passwordless sudo.".into()
                    } else if pf.can_elevate {
                        "You’ll be asked for administrator permission when installation starts."
                            .into()
                    } else {
                        "You can test or save a plan. Installing requires sudo or pkexec."
                            .into()
                    },
                ),
                (
                    "Network",
                    if pf.network_online { "ok" } else { "warn" },
                    net_det,
                ),
                (
                    "System files",
                    if pf.flake_found { "ok" } else { "fail" },
                    format!(
                        "{} ({})",
                        pf.flake_dir,
                        if pf.flake_found {
                            "verified"
                        } else {
                            "missing flake.nix"
                        }
                    ),
                ),
                (
                    "Environment",
                    "ok",
                    format!(
                        "{} · {} · Swap {} MiB",
                        if pf.is_live_cd {
                            "Live Installer Media"
                        } else {
                            "Installed Host"
                        },
                        if pf.has_battery {
                            "Laptop / Battery"
                        } else {
                            "Desktop / AC Power"
                        },
                        pf.swap_mib
                    ),
                ),
            ];

            panel(&t)
                .child(section_header(
                    "Hardware check",
                    Some("Check warnings before continuing."),
                    None,
                    &t,
                ))
                .child(tiles)
                .when(elig_n == 0, |d| {
                    d.child(callout(
                        BadgeTone::Warn,
                        "No available drive",
                        "Connect a drive and choose Rescan hardware in Installation tools below. Open the drive list to see why a drive is locked.",
                        None,
                        &t,
                    ))
                })
                .children(rows.into_iter().map(|(k, st, val)| {
                    list_row(&t).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(badge(st.to_ascii_uppercase(), BadgeTone::from_status(st), &t))
                            .child(div().w(px(100.0)).flex_shrink_0().text_size(px(12.0)).font_weight(gpui::FontWeight::BOLD).text_color(t.fg).child(k))
                            .child(div().flex_1().min_w(px(180.0)).text_size(px(12.0)).text_color(t.fg_muted).child(val)),
                    )
                }))
        } else {
            panel(&t)
                .child(section_header("Hardware check", None, None, &t))
                .child(loading_state(
                    "Scanning hardware, PCI devices, firmware, and drives...",
                    &t,
                ))
        };

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(hw_panel)
            .child(
                div().w_full().flex().flex_row().justify_end().child(
                    btn(
                        "in-s1-next",
                        if self.installer.preflight.as_ref().is_some_and(|p| {
                            !p.disks.iter().any(|d| d.eligible())
                        }) {
                            "Inspect drives →"
                        } else {
                            "Choose a drive →"
                        },
                        BtnVariant::Primary,
                        false,
                        &t,
                    )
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
        let disk_str = self.installer.disk.read(cx).text().trim().to_string();

        let disks_body: AnyElement = match &self.installer.preflight {
            Some(pf) if !pf.disks.is_empty() => div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .children(pf.disks.iter().enumerate().map(|(ix, d)| {
                    let is_selected = d.path == disk_str;
                    let bdg = if d.is_live_media {
                        badge("PROTECTED (IN USE)", BadgeTone::Warn, &t)
                    } else if d.read_only {
                        badge("READ-ONLY", BadgeTone::Warn, &t)
                    } else if is_selected {
                        badge("SELECTED", BadgeTone::Ok, &t)
                    } else {
                        badge("AVAILABLE", BadgeTone::Info, &t)
                    };
                    let parts = if d.partitions.is_empty() {
                        "Empty / unpartitioned".into()
                    } else {
                        d.partitions.join(", ")
                    };
                    let dpath = d.path.clone();
                    let elig = d.eligible();
                    list_row(&t)
                        .when(is_selected, |row| row.bg(t.panel_bg).border_color(t.primary))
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
                                        .child(code_pill(d.path.clone(), &t))
                                        .child(bdg)
                                        .when(d.removable, |d| d.child(code_pill("USB / REMOVABLE", &t))),
                                )
                                .child(div().w_full().min_w_0().text_size(px(12.5)).font_weight(gpui::FontWeight::MEDIUM).text_color(t.fg).child(format!(
                                    "{} · {} ({})",
                                    d.size_gib, d.model, d.transport
                                )))
                                .child(div().w_full().min_w_0().text_size(px(11.5)).text_color(t.fg_muted).child(format!("Current partitions: {}", parts))),
                        )
                        .child(btn_click(
                            format!("in-dsel-{}", ix),
                            if is_selected { "Selected ✓" } else { "Select Drive" },
                            if is_selected { BtnVariant::Primary } else { BtnVariant::Tonal },
                            !elig || is_selected,
                            &t,
                            cx.listener(move |this, _, _, cx| {
                                this.installer.disk.update(cx, |i, cx| i.set_text(dpath.clone(), cx));
                                cx.notify();
                            }),
                        ))
                }))
                .into_any_element(),
            Some(_) => empty_state(
                "No Target Drives Found",
                "No eligible storage drives were detected under /sys/block. Connect a drive and click Rescan hardware.",
                &t,
            )
            .into_any_element(),
            None => loading_state("Scanning storage drives...", &t).into_any_element(),
        };

        let disks_panel = panel(&t)
            .child(section_header(
                "Installation drive",
                Some("The drive running this session is locked for safety."),
                None,
                &t,
            ))
            .child(disks_body);

        let part_bar = div()
            .w_full()
            .min_w_0()
            .p(px(6.0))
            .rounded(px(6.0))
            .bg(t.inset_bg)
            .border_1()
            .border_color(t.hairline_strong)
            .flex()
            .flex_row()
            .flex_wrap()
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
                    .child("EFI Boot · 1 GiB FAT32 (/boot)"),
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
                        .child("LUKS2 Encryption (Argon2id)"),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(220.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .bg(t.ok_bg)
                    .border_1()
                    .border_color(t.part_btrfs)
                    .text_size(px(11.5))
                    .text_color(t.fg)
                    .child("Btrfs (zstd) · /nix · /persist · snapshots (Remaining space)"),
            );

        let show_ded_luks = self.installer.encryption && !self.installer.use_login_pw_luks;
        let enc_panel = panel(&t)
            .child(section_header(
                "Disk Layout & Encryption",
                Some("Preview of the partitions created automatically on your selected drive"),
                Some(
                    btn(
                        "in-adv-tog",
                        if self.installer.show_advanced_target { "Hide Advanced" } else { "Advanced Options" },
                        BtnVariant::Secondary,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.installer.show_advanced_target = !this.installer.show_advanced_target;
                        cx.notify();
                    }))
                    .into_any_element(),
                ),
                &t,
            ))
            .child(part_bar)
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(11.5))
                    .text_color(t.fg_muted)
                    .child(format!(
                        "Selected drive: {}  ·  Root `/`: Ephemeral RAM tmpfs  ·  Swap: Compressed Zram",
                        if disk_str.is_empty() { "(none selected)" } else { &disk_str }
                    )),
            )
            .child(separator(&t))
            .child(kv_row(
                "Encrypt Entire Drive (LUKS2)",
                toggle_switch("in-enc-sw", self.installer.encryption, &t, cx.listener(|this, _, _, cx| {
                    this.installer.encryption = !this.installer.encryption;
                    cx.notify();
                }))
                .into_any_element(),
                &t,
            ))
            .child(div().w_full().min_w_0().text_size(px(11.5)).text_color(t.fg_muted).child(
                if self.installer.encryption {
                    "Recommended for laptops and desktops — protects all personal data at rest. You will enter a passphrase once when turning on your PC."
                } else {
                    "Disk encryption is off. Your PC will boot directly to the login screen without a disk unlock prompt."
                },
            ))
            .when(self.installer.encryption, |d| {
                d.child(checkbox(
                    "in-luks-same",
                    self.installer.use_login_pw_luks,
                    "Use my login password as the disk unlock passphrase (simpler)",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.installer.use_login_pw_luks = !this.installer.use_login_pw_luks;
                        cx.notify();
                    }),
                ))
            })
            .when(show_ded_luks, |d| {
                let lp1 = self.installer.luks_pw1.read(cx).text();
                let lp2 = self.installer.luks_pw2.read(cx).text();
                let (l_txt, l_tone) = if lp1.is_empty() {
                    ("Enter a disk encryption passphrase", BadgeTone::Warn)
                } else if lp2.is_empty() {
                    ("Confirm disk encryption passphrase", BadgeTone::Muted)
                } else if lp1 == lp2 {
                    ("Passphrases match ✓", BadgeTone::Ok)
                } else {
                    ("Passphrases do not match", BadgeTone::Err)
                };
                d.child(kv_row("Disk Unlock Passphrase", self.installer.luks_pw1.clone().into_any_element(), &t))
                    .child(kv_row("Confirm Passphrase", self.installer.luks_pw2.clone().into_any_element(), &t))
                    .child(kv_row("Passphrase Status", badge(l_txt, l_tone, &t).into_any_element(), &t))
            })
            .when(self.installer.show_advanced_target, |d| {
                d.child(separator(&t))
                    .child(eyebrow("ADVANCED TARGET PATHS", &t))
                    .child(kv_row("Target Disk Device", self.installer.disk.clone().into_any_element(), &t))
                    .child(kv_row("Target Mount Root", self.installer.target_root.clone().into_any_element(), &t))
                    .child(div().w_full().min_w_0().text_size(px(11.5)).text_color(t.fg_muted).child(
                        "Live installation always mounts at '/mnt'. Custom mount roots are only used for Simulation / Dry-Run staging or Target Repair.",
                    ))
            });

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(disks_panel)
            .child(enc_panel)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        btn("in-s2-back", "← Back", BtnVariant::Secondary, false, &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.installer.current_step = 0;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        btn(
                            "in-s2-next",
                            "Set up account →",
                            BtnVariant::Primary,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.installer.current_step = 2;
                            cx.notify();
                        })),
                    ),
            )
            .into_any_element()
    }

    fn render_installer_step3(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let p1 = self.installer.pw1.read(cx).text();
        let p2 = self.installer.pw2.read(cx).text();
        let (match_txt, match_tone) = if p1.is_empty() && !self.installer.pw_hash_cache.is_empty() {
            ("Using imported preseed password hash", BadgeTone::Ok)
        } else if p1.is_empty() {
            ("Enter a login password", BadgeTone::Warn)
        } else if p2.is_empty() {
            ("Confirm your password", BadgeTone::Muted)
        } else if p1 == p2 {
            ("Passwords match ✓", BadgeTone::Ok)
        } else {
            ("Passwords do not match", BadgeTone::Err)
        };

        let id_panel = panel(&t)
            .child(section_header(
                "Computer Name & User Account",
                Some("Your password is hashed securely with yescrypt and stored in /persist/secrets (mode 0600)"),
                None,
                &t,
            ))
            .child(kv_row("Computer Name (Hostname)", self.installer.hostname.clone().into_any_element(), &t))
            .child(kv_row("Username (lowercase)", self.installer.username.clone().into_any_element(), &t))
            .child(kv_row("Login Password", self.installer.pw1.clone().into_any_element(), &t))
            .child(kv_row("Confirm Password", self.installer.pw2.clone().into_any_element(), &t))
            .child(kv_row("Status", badge(match_txt, match_tone, &t).into_any_element(), &t));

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
                    if active {
                        BtnVariant::ChipActive
                    } else {
                        BtnVariant::ChipIdle
                    },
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
                "Region, Keyboard & DNS",
                Some("Language, keyboard layout, timezone, and DNS resolver preset"),
                None,
                &t,
            ))
            .child(kv_row("Language / Locale", self.installer.locale.clone().into_any_element(), &t))
            .child(kv_row("Keyboard Layout", self.installer.keyboard.clone().into_any_element(), &t))
            .child(kv_row("Timezone (IANA)", self.installer.timezone.clone().into_any_element(), &t))
            .child(kv_row("DNS Resolver", dns_sel, &t))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(11.5))
                    .text_color(t.fg_muted)
                    .child("System uses DNS from your network. Choose a provider to override it."),
            );

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(split_two_col(
                id_panel.into_any_element(),
                reg_panel.into_any_element(),
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        btn("in-s3-back", "← Back", BtnVariant::Secondary, false, &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.installer.current_step = 1;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        btn(
                            "in-s3-next",
                            "Choose profile and theme →",
                            BtnVariant::Primary,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.installer.current_step = 3;
                            cx.notify();
                        })),
                    ),
            )
            .into_any_element()
    }

    fn render_installer_step4(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let detail = profile_detail_for(&self.installer.profile, &self.installer.profile);
        let gpu_line = if self.installer.gpus_cache.is_empty() {
            "Graphics: Standard framebuffer / auto-detect".to_string()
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

        let is_origin = self.installer.edition == "origin";
        let edition_row = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(eyebrow("0 · CHOOSE STRATAOS EDITION", &t))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(
                        btn(
                            "in-ed-origin",
                            "StrataOS Origin (Recommended)",
                            if is_origin {
                                BtnVariant::ChipActive
                            } else {
                                BtnVariant::ChipIdle
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.installer.edition = "origin".into();
                            if this.installer.palette == "obsidian-cyan" {
                                this.installer.palette = "origin-stone".into();
                                this.update_tokens("origin-stone", cx);
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        btn(
                            "in-ed-standard",
                            "StrataOS Standard",
                            if !is_origin {
                                BtnVariant::ChipActive
                            } else {
                                BtnVariant::ChipIdle
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.installer.edition = "standard".into();
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(11.5))
                    .text_color(t.fg_muted)
                    .child(if is_origin {
                        "Minimal persistent storage, built-in recovery snapshots and fewer desktop services."
                    } else {
                        "Standard workstation defaults with extended persistence and Flatpak."
                    }),
            );

        let prof_col = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(edition_row)
            .child(eyebrow("SYSTEM PROFILE", &t))
            .child(
                div()
                    .w_full()
                    .min_w_0()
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
                            if active {
                                BtnVariant::ChipActive
                            } else {
                                BtnVariant::ChipIdle
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.installer.profile = pv.clone();
                            cx.notify();
                        }))
                    })),
            )
            .when(detail.desktop_enabled, |col| {
                col.child(eyebrow("DESKTOP ENVIRONMENT", &t)).child(
                    div().flex().flex_wrap().gap(px(6.0)).children(
                        crate::contract::desktop_environments().iter().map(|&env| {
                            let variant = if self.installer.desktop_environment == env {
                                BtnVariant::ChipActive
                            } else {
                                BtnVariant::ChipIdle
                            };
                            btn(
                                format!("in-desktop-{env}"),
                                desktop_label(&self.installer.profile, env),
                                variant,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.installer.desktop_environment = env.into();
                                cx.notify();
                            }))
                        }),
                    ),
                )
            })
            .child(
                inset_box(&t)
                    .child(eyebrow(
                        format!("PROFILE · {}", detail.title.to_ascii_uppercase()),
                        &t,
                    ))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(px(12.0))
                            .text_color(t.fg)
                            .child(detail.summary),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(px(11.5))
                            .text_color(t.fg_muted)
                            .child(format!(
                                "Desktop: {} · Scheduler: {} · Power: {} · Persistence: {}",
                                desktop_label(
                                    &self.installer.profile,
                                    &self.installer.desktop_environment,
                                ),
                                detail.scheduler,
                                detail.power_policy,
                                detail.recommended_persistence
                            )),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(px(11.5))
                            .text_color(t.fg_muted)
                            .child(gpu_line),
                    ),
            );

        let pal_col = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(eyebrow("COLOR THEME", &t))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.0))
                    .children(palettes().iter().map(|&p| {
                        let active = self.installer.palette == p;
                        let pv = p.to_string();
                        btn(
                            format!("in-pa-{}", p),
                            get_theme(p).name,
                            if active {
                                BtnVariant::ChipActive
                            } else {
                                BtnVariant::ChipIdle
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.installer.palette = pv.clone();
                            this.update_tokens(&pv, cx);
                        }))
                    })),
            )
            .child(
                inset_box(&t)
                    .child(eyebrow(
                        format!(
                            "{} · {} · WCAG {}",
                            th.name,
                            th.mode.to_ascii_uppercase(),
                            th.contrast
                        ),
                        &t,
                    ))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(px(12.0))
                            .text_color(t.fg_muted)
                            .child(th.description),
                    )
                    .child(super::design_system::theme_preview(th)),
            );

        let prof_panel = panel(&t)
            .child(section_header(
                "Profile & theme",
                Some("Select a color theme to preview it in this installer."),
                None,
                &t,
            ))
            .child(split_two_col(
                prof_col.into_any_element(),
                pal_col.into_any_element(),
            ));

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(prof_panel)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        btn("in-s4-back", "← Back", BtnVariant::Secondary, false, &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.installer.current_step = 2;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        btn(
                            "in-s4-next",
                            "Review choices →",
                            BtnVariant::Primary,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.installer.mounts_cache =
                                std::fs::read_to_string("/proc/mounts").unwrap_or_default();
                            this.installer.current_step = 4;
                            cx.notify();
                        })),
                    ),
            )
            .into_any_element()
    }

    fn render_installer_step5(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let wiz = self.read_installer_wizard_state(cx);
        let val_res = wiz.validate(&self.installer.mounts_cache, !self.cfg.dry_run.value);
        let is_valid = val_res.is_ok();

        let val_block = match val_res {
            Ok(()) => callout(
                BadgeTone::Ok,
                "✓ Ready to Install",
                "Your choices passed validation. Check the drive name before you confirm.",
                None,
                &t,
            ),
            Err(errs) => callout(
                BadgeTone::Err,
                "Please Fix These Issues Before Installing",
                errs.into_iter().map(|e| format!("• {}", e)).collect::<Vec<_>>().join("\n"),
                None,
                &t,
            ),
        };

        let summary_rows = [
            (
                "Edition",
                if wiz.edition == "origin" {
                    "StrataOS Origin".into()
                } else {
                    "StrataOS Standard".into()
                },
                3usize,
            ),
            ("Target Drive", wiz.disk.clone(), 1usize),
            (
                "Disk Encryption",
                if wiz.encryption {
                    if wiz.use_login_pw_for_luks {
                        "LUKS2 Enabled (same as login password)".into()
                    } else {
                        "LUKS2 Enabled (dedicated passphrase)".into()
                    }
                } else {
                    "Disabled (plain Btrfs)".into()
                },
                1,
            ),
            (
                "Computer / Account",
                format!("{} / {}", wiz.hostname, wiz.username),
                2,
            ),
            (
                "Region & Keyboard",
                format!(
                    "{} · keymap {} · {}",
                    wiz.locale, wiz.keyboard_layout, wiz.timezone
                ),
                2,
            ),
            ("DNS Resolver", wiz.dns_mode.clone(), 2),
            (
                "Role, Desktop & Theme",
                format!(
                    "{} · {} · {}",
                    wiz.profile,
                    desktop_label(&wiz.profile, &wiz.desktop_environment),
                    wiz.palette
                ),
                3,
            ),
            (
                "Graphics",
                if wiz.gpus.is_empty() {
                    "Auto / Framebuffer".into()
                } else {
                    format!(
                        "{}{}",
                        wiz.gpus.join(" + "),
                        if wiz.prime.is_some() {
                            " (Hybrid PRIME)"
                        } else {
                            ""
                        }
                    )
                },
                3,
            ),
        ];

        let rev_panel = panel(&t)
            .child(section_header(
                "Installation plan",
                Some("Double-check your selected drive and settings — the target drive will be completely erased"),
                Some(
                    btn("in-exp", "Save setup…", BtnVariant::Secondary, false, &t).on_click(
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
            .children(summary_rows.into_iter().enumerate().map(|(ix, (k, v, edit_step))| {
                list_row(&t)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(200.0))
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(10.0))
                            .child(div().w(px(150.0)).flex_shrink_0().text_size(px(12.0)).text_color(t.fg_muted).child(k))
                            .child(code_pill(v, &t)),
                    )
                    .child(
                        btn(format!("in-rev-ed-{}", ix), "Edit", BtnVariant::Secondary, false, &t)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.installer.current_step = edit_step;
                                cx.notify();
                            })),
                    )
            }))
            .child(separator(&t))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(btn("in-s5-back", "← Back", BtnVariant::Secondary, false, &t).on_click(cx.listener(|this, _, _, cx| {
                                this.installer.current_step = 3;
                                cx.notify();
                            })))
                            .child(btn("in-dry-stage", "Test plan", BtnVariant::Tonal, false, &t).on_click(cx.listener(|this, _, _, cx| {
                                let wiz = this.read_installer_wizard_state(cx);
                                let cfg = this.cfg.clone();
                                this.run_action(
                                    "Validating & simulating installation plan...",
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
                                            "Dry-run validation passed for '{}' (no disks modified).",
                                            wiz.disk
                                        ))
                                    },
                                    cx,
                                );
                            }))),
                    )
                    .child(btn_click(
                        "in-go-install",
                        "Erase Drive & Install StrataOS →",
                        BtnVariant::Danger,
                        !is_valid,
                        &t,
                        cx.listener(|this, _, _, cx| {
                            let wiz = this.read_installer_wizard_state(cx);
                            let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
                            if let Err(errs) = wiz.validate(&mounts, !this.cfg.dry_run.value) {
                                this.set_status(false, errs.join("\n"), cx);
                                return;
                            }
                            let plan_detail = format!(
                                "Target Drive:     {} (ALL DATA WILL BE ERASED)\nTarget Root:      {}\nComputer / User:  {} / {}\nSystem Profile:   {} · {}\nColor Theme:      {}\nLUKS2 Encryption: {}\nLocalization:     {}, keymap={}, tz={}\nDNS Policy:       {}\nSimulation Mode:  {}",
                                wiz.disk,
                                wiz.target_root.display(),
                                wiz.hostname,
                                wiz.username,
                                wiz.profile,
                                desktop_label(&wiz.profile, &wiz.desktop_environment),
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
                                format!("DESTRUCTIVE OPERATION: Erase ALL data on {} and install StrataOS 2.0?", wiz.disk),
                                Some(plan_detail),
                                "Erase Drive & Install",
                                true,
                                ConfirmAction::ExecuteInstall { wiz: Box::new(wiz) },
                                cx,
                            );
                        }),
                    )),
            );

        rev_panel.into_any_element()
    }

    fn render_installer_step6(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let pct = self.installer.job_percent.min(100);
        let elapsed_str = match self.installer.job_elapsed_secs {
            Some(s) if self.installer.job_ok.is_some() => {
                let total = s.round() as u64;
                if total >= 60 {
                    format!("Finished in {}m {}s", total / 60, total % 60)
                } else {
                    format!("Finished in {:.1}s", s)
                }
            }
            Some(s) => {
                let secs = s.floor() as u64;
                if secs >= 60 {
                    format!("Elapsed: {}m {:02}s", secs / 60, secs % 60)
                } else {
                    format!("Elapsed: {}s", secs)
                }
            }
            None => "Elapsed: 0s".into(),
        };

        let failed = self.installer.job_ok == Some(false);
        let succeeded = self.installer.job_ok == Some(true);
        let wiz = self.read_installer_wizard_state(cx);

        let stages = [
            (
                "1 · Preflight Checks, Flake Staging & Memory Guard",
                0usize,
                14usize,
            ),
            (
                "2 · Disk Partitioning, Encryption & Btrfs Subvolumes",
                15,
                44,
            ),
            ("3 · User Credentials, Machine-ID & Hardware Config", 45, 57),
            ("4 · NixOS Packages & UEFI Bootloader Installation", 58, 95),
            ("5 · Target Verification & Finalization", 96, 100),
        ];

        let mut root_col = div().w_full().min_w_0().flex().flex_col().gap(px(14.0));

        // Prominent Final Completion Screen right at the TOP when installation finishes!
        if succeeded {
            let completion_hero = panel_active(&t)
                .border_color(t.ok_fg)
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(240.0))
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(badge("INSTALLATION COMPLETE", BadgeTone::Ok, &t))
                                        .child(code_pill(elapsed_str.clone(), &t)),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .text_size(px(18.0))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.ok_fg)
                                        .child("StrataOS 2.0 Installed Successfully"),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .text_size(px(12.5))
                                        .line_height(px(18.0))
                                        .text_color(t.fg)
                                        .child(self.installer.job_summary.clone()),
                                ),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(metric_tile("TARGET DRIVE", wiz.disk.clone(), if wiz.encryption { "LUKS2 + Btrfs" } else { "GPT + Btrfs" }, BadgeTone::Ok, &t))
                        .child(metric_tile("ACCOUNT", wiz.username.clone(), format!("Host: {}", wiz.hostname), BadgeTone::Ok, &t))
                        .child(metric_tile("SYSTEM PROFILE", wiz.profile.clone(), format!("Theme: {}", wiz.palette), BadgeTone::Info, &t))
                        .child(metric_tile("BOOTLOADER", "Verified", "UEFI systemd-boot ready", BadgeTone::Ok, &t)),
                )
                .child(
                    inset_box(&t)
                        .child(eyebrow("NEXT STEPS", &t))
                        .child(div().w_full().min_w_0().text_size(px(12.0)).line_height(px(19.0)).text_color(t.fg).child(
                            "1. Click \"Restart Now\" below to boot into your new StrataOS 2.0 system.\n\
                             2. Unplug your USB drive or detach the Live ISO when the computer restarts.\n\
                             3. Sign in with your new account and open StrataOS Control Center to install apps or adjust settings.\n\
                             4. After reboot, the installation log is at /persist/var/log/strata-install.log.",
                        )),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .justify_end()
                        .gap(px(10.0))
                        .child(
                            btn("in-finish-close", "Close Installer", BtnVariant::Secondary, false, &t)
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.quit();
                                })),
                        )
                        .child(
                            btn("in-reboot", "Restart Now", BtnVariant::Primary, false, &t).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.open_confirm(
                                        "Restart Into StrataOS 2.0",
                                        "Restart the computer now to boot your newly installed StrataOS system?",
                                        Some("Remember to remove your USB / ISO installation media as soon as shutdown starts.".into()),
                                        "Restart Now",
                                        false,
                                        ConfirmAction::RebootSystem,
                                        cx,
                                    );
                                }),
                            ),
                        ),
                );
            root_col = root_col.child(completion_hero);
        }

        if failed {
            root_col = root_col.child(callout(
                BadgeTone::Err,
                "Installation Did Not Complete",
                format!(
                    "{}\n\nIf partitioning already completed, you can resume without erasing again using 'Repair Existing Target', or return to Review to adjust settings.",
                    self.installer.job_summary
                ),
                Some(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(btn("in-fail-rev", "← Back to Review", BtnVariant::Secondary, false, &t).on_click(cx.listener(|this, _, _, cx| {
                            this.installer.current_step = 4;
                            cx.notify();
                        })))
                        .child(btn("in-fail-rep", "Repair Existing Target", BtnVariant::Primary, false, &t).on_click(cx.listener(|this, _, _, cx| {
                            let root = PathBuf::from(this.installer.target_root.read(cx).text());
                            this.open_confirm(
                                "Confirm Target Repair",
                                format!("Repair machine-id and re-run nixos-install bootloader setup on '{}'?", root.display()),
                                None,
                                "Repair installation",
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

        let prog_panel = panel(&t)
            .child(section_header(
                if succeeded {
                    "Installation Summary & Phases"
                } else {
                    "Installation Progress"
                },
                Some("Each phase tracks real backend completion from preflight through post-install verification"),
                Some(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(badge(
                            format!("{}%", pct),
                            if succeeded {
                                BadgeTone::Ok
                            } else if failed {
                                BadgeTone::Err
                            } else {
                                BadgeTone::Info
                            },
                            &t,
                        ))
                        .child(code_pill(elapsed_str, &t))
                        .into_any_element(),
                ),
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(14.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(t.fg)
                    .child(self.installer.job_phase.clone()),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(12.0))
                    .text_color(t.fg_muted)
                    .child(self.installer.job_detail.clone()),
            )
            .child(progress_bar((pct as f32) / 100.0, None, &t))
            .children(stages.into_iter().map(|(title, start_p, end_p)| {
                let (b_txt, tone) = if succeeded || (pct >= 100 && !failed) || pct > end_p {
                    ("DONE", BadgeTone::Ok)
                } else if pct >= start_p {
                    if failed {
                        ("FAILED", BadgeTone::Err)
                    } else if self.installer.job_active {
                        ("IN PROGRESS", BadgeTone::Info)
                    } else {
                        ("PENDING", BadgeTone::Muted)
                    }
                } else {
                    ("PENDING", BadgeTone::Muted)
                };
                list_row(&t).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(badge(b_txt, tone, &t))
                        .child(div().flex_1().min_w(px(180.0)).text_size(px(12.5)).text_color(t.fg).child(title)),
                )
            }))
            .child(separator(&t))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.fg)
                                    .child(format!(
                                        "Live Installation Log ({} line(s))",
                                        self.installer.job_log_lines.len()
                                    )),
                            )
                            .child(
                                btn(
                                    "in-tog-log",
                                    if self.installer.show_tech_log { "Hide Log" } else { "Show Log" },
                                    BtnVariant::Secondary,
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
                            .take(200)
                            .cloned()
                            .collect::<Vec<_>>()
                            .into_iter()
                            .rev()
                            .collect();
                        d.child(
                            div()
                                .id("in-tech-log-scroll")
                                .w_full()
                                .min_w_0()
                                .h(px(240.0))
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
                                .when(tail.is_empty(), |d2| {
                                    d2.child(div().text_color(t.fg_muted).child("Waiting for installer output..."))
                                })
                                .children(tail.into_iter().map(|ln| div().w_full().min_w_0().flex_shrink_0().child(ln))),
                        )
                    }),
            );

        root_col.child(prog_panel).into_any_element()
    }
}
