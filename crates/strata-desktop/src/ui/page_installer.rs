//! Guided 6-Step Graphical System Installer (`installer`).

use super::design_system::{
    btn, btn_click, card, checkbox_row, choice_card, icon, icon_btn_icon, notice, progress_bar, row,
    row_icon, row_text, rows_card, section_title, segment, segmented_bar, status_badge,
    status_card, status_text, switch, theme_preview, BadgeTone, BtnVariant,
};
use super::state::{ConfirmAction, PathTarget};
use super::StrataApp;
use crate::contract::{dns_modes, palettes, profiles};
use crate::installer::{
    capture_disk_identity, format_bytes_human, is_network_install_media, stage_dry_run_install,
    verify_unchanged_disk, InstallerWizardState, PreflightReport,
};
use crate::state::profile_detail_for;
use crate::theme::get_theme;
use crate::ProgressEvent;
use gpui::{div, prelude::*, px, AnyElement, App, Context, Div, FontWeight, Window};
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
    ("System check", "Welcome to StrataOS", "Check this computer before choosing a drive. You’ll review the plan before anything is erased."),
    ("Drive & encryption", "Choose where to install", "The selected drive will be erased during installation. Back up anything you want to keep."),
    ("Account", "Set up your account", "Choose a login, password, keyboard layout and time zone."),
    ("Desktop", "Choose your desktop", "Choose a profile, desktop and color theme. The server profile runs without a desktop."),
    ("Review", "Review installation", "Review the target drive and account. Use Edit to change a selection before continuing."),
    ("Install", "Installation status", "Follow the current operation or open the log for details."),
];

fn footer_bar(
    t: &crate::theme::DesignTokens,
    left: AnyElement,
    right: AnyElement,
) -> Div {
    div()
        .w_full()
        .min_w(px(0.0))
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .flex_none()
        .px(px(26.0))
        .py(px(14.0))
        .bg(t.headerbar_bg)
        .border_t_1()
        .border_color(t.border)
        .child(left)
        .child(right)
}

fn form_field(label: &str, control: AnyElement, t: &crate::theme::DesignTokens) -> Div {
    div()
        .w_full()
        .min_w(px(0.0))
        .px(px(14.0))
        .py(px(10.0))
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(t.fg_secondary)
                .child(label.to_string()),
        )
        .child(control)
}

impl StrataApp {
    pub(super) fn apply_preflight_report(&mut self, pf: &PreflightReport, cx: &mut Context<Self>) {
        if !self.installer.preseed_imported {
            self.installer.gpus_cache = pf.gpus.clone();
            self.installer.prime_cache = pf.prime.clone();
            if let Some(elig) = pf.disks.iter().find(|d| d.eligible()) {
                self.installer.selected_disk = elig.identity.clone();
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
                self.installer.selected_disk = loaded.disk_identity.or_else(|| {
                    capture_disk_identity(loaded.disk.trim()).ok()
                });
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
            disk_identity: self.installer.selected_disk.clone(),
        }
    }

    pub(super) fn prepare_installer_job(&mut self, headline: &str) {
        self.installer.current_step = 5;
        self.installer.job_active = true;
        self.installer.job_simulation = self.cfg.dry_run.value;
        self.installer.job_started = Some(Instant::now());
        self.installer.job_elapsed_secs = Some(0.0);
        self.installer.job_ok = None;
        self.installer.job_percent = 3;
        if self.installer.job_simulation {
            self.installer.job_phase = "Running simulation".into();
            self.installer.job_detail = "Checking the plan without partitioning the drive.".into();
        } else {
            self.installer.job_phase = headline.to_string();
            self.installer.job_detail = "Starting privileged installation worker...".into();
        }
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
        }
        self.installer.job_phase = match (self.installer.job_simulation, ok) {
            (true, true) => "Simulation complete",
            (true, false) => "Simulation failed",
            (false, true) => "Installation complete",
            (false, false) => "Installation did not finish",
        }.into();
        self.installer.job_detail = summary.to_string();
        self.installer.job_summary = summary.to_string();
    }

    pub(super) fn render_page_installer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let current = self.installer.current_step.min(5);
        let (_, title, hint) = WIZARD_STEPS[current];
        let (title, hint) = if current == 5 && self.installer.job_simulation {
            ("Simulation status", "No drive is partitioned and no operating system is installed.")
        } else {
            (title, hint)
        };

        let hdr_btns = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(btn_click(
                "in-imp",
                "Load saved setup…",
                BtnVariant::Flat,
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
                BtnVariant::Flat,
                self.installer.job_active,
                &t,
                cx.listener(|this, _, _, cx| {
                    let root = PathBuf::from(this.installer.target_root.read(cx).text());
                    let msg = format!(
                        "Resume installation by regenerating machine-id and re-running nixos-install bootloader setup on '{}'?",
                        root.display()
                    );
                    this.open_confirm(
                        "Confirm target repair",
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

        let compact = window.viewport_size().width < px(960.0);
        let header = div()
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(12.0))
            .px(px(20.0))
            .h(px(56.0))
            .bg(t.headerbar_bg)
            .border_b_1()
            .border_color(t.border)
            .child(super::design_system::strata_mark(&t))
            .child(
                div()
                    .flex_1()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::BOLD)
                    .child("Install StrataOS"),
            )
            .when(current <= 1, |d| d.child(btn_click(
                "in-rescan",
                "Rescan hardware",
                BtnVariant::Regular,
                self.installer.loading || self.installer.job_active,
                &t,
                cx.listener(|this, _, _, cx| {
                    this.installer.preseed_imported = false;
                    this.trigger_async_preflight(
                        Some("Re-scanned system hardware and block devices."),
                        cx,
                    );
                }),
            )));
        let header = header.when(self.cfg.dry_run.value, |left| {
            left.child(
                status_badge("Exit simulation", BadgeTone::Warn, &t)
                    .id("exit-simulation")
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.cfg.dry_run.value && this.active_modal.is_none()
                            && !this.worker_busy && !this.installer.job_active
                        {
                            this.execute_palette_target("act:toggle_dry_run", cx);
                        }
                    })),
            )
        });

        let steps = self.installer_steps(current, compact, window.viewport_size().width >= px(760.0), cx);
        let (body, footer) = match current {
            0 => self.render_installer_step1(cx),
            1 => self.render_installer_step2(cx),
            2 => self.render_installer_step3(window.viewport_size().width < px(680.0), cx),
            3 => self.render_installer_step4(cx),
            4 => self.render_installer_step5(cx),
            _ => (self.render_installer_step6(cx), div()),
        };
        let error_banner = self.status_banner.as_ref().filter(|(ok, _)| !*ok).map(|(_, msg)| {
            notice(
                BadgeTone::Err,
                "Something didn't work",
                msg.clone(),
                Some(
                    icon_btn_icon("dismiss-error", "x", &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.status_banner = None;
                            cx.notify();
                        }))
                        .into_any_element(),
                ),
                &t,
            )
        });
        let page = div()
            .w_full()
            .max_w(px(900.0))
            .min_w_0()
            .flex_shrink_0()
            .px(px(if compact { 18.0 } else { 28.0 }))
            .py(px(22.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(24.0)).font_weight(FontWeight::BOLD).child(title))
                    .child(div().text_size(px(13.0)).text_color(t.fg_secondary).child(hint)),
            )
            .child(body)
            .when(current != 5, |d| {
                d.child(self.details("setup-tools", "Installation tools and repair", hdr_btns, cx))
            });
        let main = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .when_some(error_banner, |d, banner| d.child(banner))
            .child(
                div()
                    .id(gpui::SharedString::from(format!("installer-step-{current}")))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(div().w_full().flex().justify_center().child(page)),
            )
            .when(current < 5, |d| d.child(footer));

        div()
            .size_full()
            .bg(t.window_bg)
            .flex()
            .flex_col()
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(compact, |d| d.flex_col())
                    .child(steps)
                    .child(main),
            )
            .into_any_element()
    }

    fn installer_steps(&self, current: usize, compact: bool, show_labels: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let mut steps = div()
            .id("installer-progress")
            .flex_none()
            .flex()
            .gap(px(5.0))
            .p(px(12.0))
            .bg(t.sidebar_bg)
            .border_color(t.border)
            .when(compact, |d| d.items_center().justify_center().border_b_1())
            .when(!compact, |d| {
                d.w(px(226.0))
                    .flex_col()
                    .overflow_y_scroll()
                    .border_r_1()
                    .child(
                        div()
                            .p(px(12.0))
                            .text_size(px(12.0))
                            .text_color(t.fg_muted)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Step {} of {}", current + 1, WIZARD_STEPS.len())),
                    )
            });
        for (ix, &(label, _, _)) in WIZARD_STEPS.iter().enumerate() {
            let active = ix == current;
            let done = ix < current;
            let number = div()
                .size(px(25.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(99.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::BOLD)
                .bg(if active { t.accent } else { t.card_bg })
                .text_color(if active { t.accent_fg } else { t.fg_muted })
                .when(done, |d| d.child(icon("check", 15.0, t.accent)))
                .when(!done, |d| d.child((ix + 1).to_string()));
            steps = steps.child(
                div()
                    .id(gpui::SharedString::from(format!("in-step-{ix}")))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.0))
                    .p(px(if compact { 5.0 } else { 10.0 }))
                    .rounded(px(9.0))
                    .text_size(px(13.5))
                    .text_color(if active || done { t.fg } else { t.fg_muted })
                    .when(active, |d| d.bg(t.accent_soft).font_weight(FontWeight::SEMIBOLD))
                    .when(done && !self.installer.job_active, |d| {
                        d.cursor_pointer().hover(move |s| s.bg(t.hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.installer.current_step = ix;
                                cx.notify();
                            }))
                    })
                    .child(number)
                    .when(show_labels || active, |d| d.child(label)),
            );
        }
        steps.into_any_element()
    }

    fn render_installer_step1(&mut self, cx: &mut Context<Self>) -> (Div, Div) {
        let t = self.tokens;
        let mut content = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(14.0));

        if let Some(ref pf) = self.installer.preflight {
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
            let mut hardware = vec![
                row(&t)
                    .child(row_icon("cpu", BadgeTone::Ok, &t))
                    .child(row_text(
                        format!("{} cores · {}", pf.cpu_count, pf.cpu_uarch),
                        pf.cpu_model.clone(),
                        &t,
                    )),
                row(&t)
                    .child(row_icon(
                        "archive",
                        if pf.resource_profile.low_memory_mode {
                            BadgeTone::Warn
                        } else {
                            BadgeTone::Ok
                        },
                        &t,
                    ))
                    .child(row_text(
                        format!("{} GiB RAM", pf.memory_gib),
                        pf.resource_profile.summary.clone(),
                        &t,
                    )),
                row(&t)
                    .child(row_icon("cpu", BadgeTone::Ok, &t))
                    .child(row_text(
                        gpu_main,
                        if pf.prime.is_some() {
                            "Hybrid PRIME auto-detected"
                        } else {
                            "Single or unified graphics adapter"
                        },
                        &t,
                    )),
            ];
            let mut rows = vec![
                row(&t)
                    .child(row_icon(
                        "monitor",
                        if pf.uefi_booted {
                            BadgeTone::Ok
                        } else {
                            BadgeTone::Warn
                        },
                        &t,
                    ))
                    .child(row_text(
                        if pf.uefi_booted {
                            "UEFI ready"
                        } else {
                            "Legacy BIOS boot"
                        },
                        if pf.uefi_booted {
                            "systemd-boot is supported"
                        } else {
                            "UEFI mode is required for the default bootloader"
                        },
                        &t,
                    )),
            ];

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
            rows.push(
                row(&t)
                    .child(row_icon(
                        "shield",
                        if pf.can_elevate {
                            BadgeTone::Ok
                        } else {
                            BadgeTone::Warn
                        },
                        &t,
                    ))
                    .child(row_text(
                        "Administrator access",
                        if pf.is_root {
                            "Running as root"
                        } else if pf.has_passwordless_sudo {
                            "Administrator access available"
                        } else if pf.can_elevate {
                            "Administrator permission will be requested"
                        } else {
                            "You can test or save a plan. Installing requires sudo or pkexec."
                        },
                        &t,
                    )),
            );
            rows.push(
                row(&t)
                    .child(row_icon(
                        "globe",
                        if pf.network_online {
                            BadgeTone::Ok
                        } else {
                            BadgeTone::Warn
                        },
                        &t,
                    ))
                    .child(row_text("Network", net_det, &t)),
            );
            rows.push(
                row(&t)
                    .child(row_icon(
                        "folder",
                        if pf.flake_found {
                            BadgeTone::Ok
                        } else {
                            BadgeTone::Err
                        },
                        &t,
                    ))
                    .child(row_text(
                        "System files",
                        format!(
                            "{} ({})",
                            pf.flake_dir,
                            if pf.flake_found {
                                "verified"
                            } else {
                                "missing flake.nix"
                            }
                        ),
                        &t,
                    )),
            );
            hardware.push(
                row(&t)
                    .child(row_icon("power", BadgeTone::Ok, &t))
                    .child(row_text(
                        format!(
                            "{} · {} · Swap {} MiB",
                            if pf.is_live_cd {
                                "Live installer media"
                            } else {
                                "Installed host"
                            },
                            if pf.has_battery {
                                "Laptop / battery"
                            } else {
                                "Desktop / AC power"
                            },
                            pf.swap_mib
                        ),
                        "Environment",
                        &t,
                    )),
            );

            let (tone, title, detail) = if elig_n == 0 {
                (
                    BadgeTone::Warn,
                    "No available drive".to_string(),
                    "Connect a drive and choose Rescan hardware, or inspect the drive list to see why a drive is locked.".to_string(),
                )
            } else {
                (
                    BadgeTone::Ok,
                    format!("{elig_n} available drive{}", if elig_n == 1 { "" } else { "s" }),
                    format!("{} detected in {} ms. Choose the installation drive in the next step.", pf.disks.len(), pf.preflight_ms),
                )
            };
            content = content
                .child(status_card("disk", tone, title, detail, None, &t))
                .child(rows_card(&t, rows))
                .child(self.details(
                    "installer-hardware",
                    "Hardware details",
                    rows_card(&t, hardware),
                    cx,
                ));
        } else {
            content = content.child(rows_card(
                &t,
                vec![row(&t)
                    .child(row_icon("refresh", BadgeTone::Info, &t))
                    .child(row_text(
                        "Scanning hardware…",
                        "PCI devices, firmware, and storage drives are being checked.",
                        &t,
                    ))],
            ));
        }

        let no_drive = self
            .installer
            .preflight
            .as_ref()
            .is_some_and(|p| !p.disks.iter().any(|d| d.eligible()));
        let footer = footer_bar(
            &t,
            div()
                .text_size(px(11.5))
                .text_color(t.fg_muted)
                .child("You can go back at any time before installation starts.")
                .into_any_element(),
            btn(
                "in-s1-next",
                if no_drive {
                    "Inspect drives"
                } else {
                    "Choose a drive"
                },
                BtnVariant::Suggested,
                false,
                &t,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.installer.current_step = 1;
                cx.notify();
            }))
            .into_any_element(),
        );
        (content, footer)
    }

    fn render_installer_step2(&mut self, cx: &mut Context<Self>) -> (Div, Div) {
        let t = self.tokens;
        let disk_str = self.installer.disk.read(cx).text().trim().to_string();

        let disks_body: AnyElement = match &self.installer.preflight {
            Some(pf) if !pf.disks.is_empty() => {
                let mut cards: Vec<AnyElement> = Vec::new();
                for (ix, d) in pf.disks.iter().enumerate() {
                    let is_selected = d.path == disk_str;
                    let parts = if d.partitions.is_empty() {
                        "Empty / unpartitioned".into()
                    } else {
                        d.partitions.join(", ")
                    };
                    let state = if d.is_live_media {
                        "Protected — running live media"
                    } else if d.read_only {
                        "Read-only"
                    } else if is_selected {
                        "Selected"
                    } else if d.eligible() {
                        "Available"
                    } else {
                        "Not eligible"
                    };
                    let title = format!("{} · {} ({})", d.size_gib, d.model, d.transport);
                    let sub = format!("{} · {} · {}", d.path, state, parts);
                    let dpath = d.path.clone();
                    let identity = d.identity.clone();
                    let elig = d.eligible();
                    let mut card_choice = choice_card(
                        format!("in-dsel-{}", ix),
                        is_selected,
                        title,
                        sub,
                        &t,
                    );
                    if elig && !is_selected {
                        card_choice = card_choice.on_click(cx.listener(move |this, _, _, cx| {
                            this.installer.selected_disk = identity.clone();
                            this.installer
                                .disk
                                .update(cx, |i, cx| i.set_text(dpath.clone(), cx));
                            cx.notify();
                        }));
                    }
                    cards.push(card_choice.into_any_element());
                }
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .children(cards)
                    .into_any_element()
            }
            Some(_) => rows_card(
                &t,
                vec![row(&t)
                    .child(row_icon("alert", BadgeTone::Warn, &t))
                    .child(row_text(
                        "No target drives found",
                        "Connect a drive and choose Rescan hardware to check again.",
                        &t,
                    ))],
            )
            .into_any_element(),
            None => rows_card(
                &t,
                vec![row(&t)
                    .child(row_icon("refresh", BadgeTone::Info, &t))
                    .child(row_text(
                        "Scanning storage drives…",
                        "This usually takes a moment.",
                        &t,
                    ))],
            )
            .into_any_element(),
        };

        let mut enc_rows: Vec<Div> = vec![row(&t)
            .child(row_icon("lock", BadgeTone::Info, &t))
            .child(row_text(
                "Encrypt this drive with LUKS2",
                "Require a passphrase when this computer starts.",
                &t,
            ))
            .child(switch(
                "in-enc-sw",
                self.installer.encryption,
                &t,
                cx.listener(|this, _, _, cx| {
                    this.installer.encryption = !this.installer.encryption;
                    cx.notify();
                }),
            ))];
        if self.installer.encryption {
            enc_rows.push(
                row(&t).child(checkbox_row(
                    "in-luks-same",
                    self.installer.use_login_pw_luks,
                    "Use my login password as the disk unlock passphrase",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.installer.use_login_pw_luks = !this.installer.use_login_pw_luks;
                        cx.notify();
                    }),
                )),
            );
        }
        if self.installer.encryption && !self.installer.use_login_pw_luks {
            let lp1 = self.installer.luks_pw1.read(cx).text();
            let lp2 = self.installer.luks_pw2.read(cx).text();
            let (l_txt, l_tone) = if lp1.is_empty() {
                ("Enter a disk encryption passphrase", BadgeTone::Warn)
            } else if lp2.is_empty() {
                ("Confirm the disk encryption passphrase", BadgeTone::Muted)
            } else if lp1 == lp2 {
                ("Passphrases match", BadgeTone::Ok)
            } else {
                ("Passphrases do not match", BadgeTone::Err)
            };
            enc_rows.push(
                form_field(
                    "Disk unlock passphrase",
                    self.installer.luks_pw1.clone().into_any_element(),
                    &t,
                )
                .border_t_1()
                .border_color(t.border),
            );
            enc_rows.push(
                form_field(
                    "Confirm passphrase",
                    self.installer.luks_pw2.clone().into_any_element(),
                    &t,
                )
                .border_t_1()
                .border_color(t.border),
            );
            enc_rows.push(
                row(&t)
                    .border_t_1()
                    .border_color(t.border)
                    .child(status_text(
                        if l_tone == BadgeTone::Ok {
                            "check-circle"
                        } else if l_tone == BadgeTone::Err {
                            "alert"
                        } else {
                            "info"
                        },
                        l_txt,
                        l_tone,
                        &t,
                    )),
            );
        }
        if self.installer.show_advanced_target {
            enc_rows.push(
                form_field(
                    "Target disk device",
                    self.installer.disk.clone().into_any_element(),
                    &t,
                )
                .border_t_1()
                .border_color(t.border),
            );
            enc_rows.push(
                form_field(
                    "Target mount root",
                    self.installer.target_root.clone().into_any_element(),
                    &t,
                )
                .border_t_1()
                .border_color(t.border),
            );
            enc_rows.push(
                row(&t)
                    .border_t_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .text_size(px(11.5))
                            .line_height(px(17.0))
                            .text_color(t.fg_muted)
                            .child("Live installation always mounts at /mnt. Custom mount roots are only used for dry-run staging or target repair."),
                    ),
            );
        }

        let adv_btn = btn(
            "in-adv-tog",
            if self.installer.show_advanced_target {
                "Hide advanced options"
            } else {
                "Advanced options"
            },
            BtnVariant::Flat,
            false,
            &t,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.installer.show_advanced_target = !this.installer.show_advanced_target;
            cx.notify();
        }))
        .into_any_element();

        let (tone, protection) = if self.installer.encryption {
            (BadgeTone::Info, "LUKS2 encryption (Argon2id)")
        } else {
            (BadgeTone::Warn, "Disk encryption is off. Data will be stored unencrypted.")
        };
        let layout_note = notice(
            tone,
            "Partition layout",
            format!("{protection} · EFI Boot (1 GiB FAT32) · Btrfs with zstd, /nix, /persist, and snapshots. Root / is an ephemeral RAM tmpfs and swap uses compressed zram."),
            None,
            &t,
        );

        let content = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(section_title(
                "Installation drive",
                Some("The drive running this session is locked for safety"),
                None,
                &t,
            ))
            .child(disks_body)
            .child(section_title(
                "Encryption",
                Some("Choose how to unlock your drive at startup"),
                Some(adv_btn),
                &t,
            ))
            .child(rows_card(&t, enc_rows))
            .child(layout_note);

        let footer = footer_bar(
            &t,
            btn("in-s2-back", "Back", BtnVariant::Flat, false, &t)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.installer.current_step = 0;
                    cx.notify();
                }))
                .into_any_element(),
            btn("in-s2-next", "Set up account", BtnVariant::Suggested, false, &t)
                .on_click(cx.listener(|this, _, _, cx| {
                    if !this.cfg.dry_run.value {
                        let disk = this.installer.disk.read(cx).text().trim().to_owned();
                        let current = match capture_disk_identity(&disk) {
                            Ok(id) => id,
                            Err(e) => return this.set_status(false, e, cx),
                        };
                        let scanned = this.installer.preflight.as_ref().and_then(|pf| {
                            pf.disks.iter().find(|d| d.path == current.path)
                        });
                        let selected = this.installer.selected_disk.as_ref()
                            .filter(|id| id.path == current.path);
                        let expected = selected.or_else(|| scanned.and_then(|d| d.identity.as_ref()));
                        if expected != Some(&current) {
                            this.set_status(false, "Drive changed or unavailable. Rescan hardware and select the drive again.", cx);
                            return;
                        }
                        this.installer.selected_disk = Some(current);
                    }
                    this.installer.current_step = 2;
                    cx.notify();
                }))
                .into_any_element(),
        );
        (content, footer)
    }

    fn render_installer_step3(&mut self, narrow: bool, cx: &mut Context<Self>) -> (Div, Div) {
        let t = self.tokens;
        let p1 = self.installer.pw1.read(cx).text();
        let p2 = self.installer.pw2.read(cx).text();
        let (match_txt, match_tone) = if p1.is_empty() && !self.installer.pw_hash_cache.is_empty() {
            ("Using the imported preseed password hash", BadgeTone::Ok)
        } else if p1.is_empty() {
            ("Enter a login password", BadgeTone::Warn)
        } else if p2.is_empty() {
            ("Confirm your password", BadgeTone::Muted)
        } else if p1 == p2 {
            ("Passwords match", BadgeTone::Ok)
        } else {
            ("Passwords do not match", BadgeTone::Err)
        };

        let pair = |first: Div, second: Div| {
            div()
                .w_full()
                .flex()
                .when(narrow, |d| d.flex_col())
                .child(first)
                .child(second)
        };
        let account_rows = vec![
            pair(
                form_field(
                    "Computer name (hostname)",
                    self.installer.hostname.clone().into_any_element(),
                    &t,
                ),
                form_field(
                    "Username",
                    self.installer.username.clone().into_any_element(),
                    &t,
                ),
            ),
            pair(
                form_field(
                    "Login password",
                    self.installer.pw1.clone().into_any_element(),
                    &t,
                ),
                form_field(
                    "Confirm password",
                    self.installer.pw2.clone().into_any_element(),
                    &t,
                ),
            ),
            row(&t).child(
                div()
                    .flex_1()
                    .min_w(px(180.0))
                    .text_size(px(11.5))
                    .text_color(t.fg_muted)
                    .child("Your login password is stored as a secure hash."),
            )
            .child(status_text(
                if match_tone == BadgeTone::Ok {
                    "check-circle"
                } else if match_tone == BadgeTone::Err {
                    "alert"
                } else {
                    "info"
                },
                match_txt,
                match_tone,
                &t,
            )),
        ];

        let dns_bar = {
            let mut bar = segmented_bar(&t);
            for &dm in dns_modes() {
                let active = self.installer.dns == dm;
                let dv = dm.to_string();
                bar = bar.child(
                    segment(format!("in-dns-{}", dm), dm, active, &t).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.installer.dns = dv.clone();
                            cx.notify();
                        },
                    )),
                );
            }
            bar
        };
        let region_rows = vec![
            pair(
                form_field(
                    "Language / locale",
                    self.installer.locale.clone().into_any_element(),
                    &t,
                ),
                form_field(
                    "Keyboard layout",
                    self.installer.keyboard.clone().into_any_element(),
                    &t,
                ),
            ),
            form_field(
                "Time zone (IANA)",
                self.installer.timezone.clone().into_any_element(),
                &t,
            ),
            row(&t)
                .child(row_icon("globe", BadgeTone::Muted, &t))
                .child(row_text(
                    "DNS resolver",
                    "System uses the DNS from your network unless you choose a provider",
                    &t,
                ))
                .child(dns_bar),
        ];

        let content = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(section_title(
                "Account",
                Some("These details protect your files and sign you in"),
                None,
                &t,
            ))
            .child(rows_card(&t, account_rows))
            .child(section_title(
                "Region and keyboard",
                Some("Language, keyboard, time, and DNS"),
                None,
                &t,
            ))
            .child(rows_card(&t, region_rows));
        let footer = footer_bar(
            &t,
            btn("in-s3-back", "Back", BtnVariant::Flat, false, &t)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.installer.current_step = 1;
                    cx.notify();
                }))
                .into_any_element(),
            btn(
                "in-s3-next",
                "Choose desktop",
                BtnVariant::Suggested,
                false,
                &t,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.installer.current_step = 3;
                cx.notify();
            }))
            .into_any_element(),
        );
        (content, footer)
    }

    fn render_installer_step4(&mut self, cx: &mut Context<Self>) -> (Div, Div) {
        let t = self.tokens;
        let detail = profile_detail_for(&self.installer.profile, &self.installer.profile);
        let gpu_line = if self.installer.gpus_cache.is_empty() {
            "Graphics: standard framebuffer or automatic detection".to_string()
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

        let origin_card = choice_card(
            "in-ed-origin",
            is_origin,
            "StrataOS Origin",
            "Minimal persistent storage, built-in recovery snapshots, and fewer desktop services",
            &t,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.installer.edition = "origin".into();
            if this.installer.palette == "obsidian-cyan" {
                this.installer.palette = "origin-stone".into();
                this.update_tokens("origin-stone", cx);
            }
            cx.notify();
        }));
        let standard_card = choice_card(
            "in-ed-standard",
            !is_origin,
            "StrataOS Standard",
            "Workstation defaults with extended persistence and Flatpak",
            &t,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.installer.edition = "standard".into();
            cx.notify();
        }));
        let edition_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title("Edition", Some("Choose what ships with the system"), None, &t))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(10.0))
                    .child(div().flex_1().min_w(px(260.0)).child(origin_card))
                    .child(div().flex_1().min_w(px(260.0)).child(standard_card)),
            );

        let profile_bar = {
            let mut bar = segmented_bar(&t);
            for &p in profiles() {
                let active = self.installer.profile == p;
                let pv = p.to_string();
                bar = bar.child(
                    segment(format!("in-pr-{}", p), p, active, &t).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.installer.profile = pv.clone();
                            cx.notify();
                        },
                    )),
                );
            }
            bar
        };
        let mut settings_rows: Vec<Div> = vec![row(&t)
            .child(row_icon("sliders", BadgeTone::Muted, &t))
            .child(row_text(
                "How will this computer be used?",
                "Sets defaults for power, performance, and storage",
                &t,
            ))
            .child(profile_bar)];
        if detail.desktop_enabled {
            let mut env_bar = segmented_bar(&t);
            for &env in crate::contract::desktop_environments() {
                let active = self.installer.desktop_environment == env;
                let ev = env.to_string();
                env_bar = env_bar.child(
                    segment(
                        format!("in-desktop-{env}"),
                        desktop_label(&self.installer.profile, env),
                        active,
                        &t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.installer.desktop_environment = ev.clone();
                        cx.notify();
                    })),
                );
            }
            settings_rows.push(
                row(&t)
                    .child(row_icon("monitor", BadgeTone::Muted, &t))
                    .child(row_text("Desktop environment", "Desktop stack installed with the system", &t))
                    .child(env_bar),
            );
        }
        settings_rows.push(
            row(&t)
                .items_start()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.fg)
                        .child(detail.title),
                )
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(t.fg_muted)
                        .child(detail.summary),
                )
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .text_size(px(11.0))
                        .text_color(t.fg_muted)
                        .child(format!(
                            "Desktop: {} · Scheduler: {} · Power: {} · Persistence: {}",
                            desktop_label(&self.installer.profile, &self.installer.desktop_environment),
                            detail.scheduler,
                            detail.power_policy,
                            detail.recommended_persistence
                        )),
                )
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .text_size(px(11.0))
                        .text_color(t.fg_muted)
                        .child(gpu_line),
                ),
        );

        let palette_bar = {
            let mut bar = segmented_bar(&t);
            for &p in palettes() {
                let active = self.installer.palette == p;
                let pv = p.to_string();
                bar = bar.child(
                    segment(format!("in-pa-{}", p), get_theme(p).name, active, &t).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.installer.palette = pv.clone();
                            this.update_tokens(&pv, cx);
                        }),
                    ),
                );
            }
            bar
        };
        let theme_card = card(&t)
            .child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(9.0))
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!(
                                        "{} · {} · contrast {}",
                                        th.name,
                                        if th.mode == "dark" { "Dark" } else { "Light" },
                                        th.contrast
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .line_height(px(17.0))
                                    .text_color(t.fg_muted)
                                    .child(th.description),
                            ),
                    )
                    .child(theme_preview(th)),
            );

        let content = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(edition_section)
            .child(section_title(
                "Profile and desktop",
                Some("You can change these later in Control Center"),
                None,
                &t,
            ))
            .child(rows_card(&t, settings_rows))
            .child(section_title(
                "Appearance",
                Some("Select a color palette to preview it in this installer"),
                None,
                &t,
            ))
            .child(card(&t).child(div().p(px(14.0)).child(palette_bar)))
            .child(theme_card);
        let footer = footer_bar(
            &t,
            btn("in-s4-back", "Back", BtnVariant::Flat, false, &t)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.installer.current_step = 2;
                    cx.notify();
                }))
                .into_any_element(),
            btn("in-s4-next", "Review installation", BtnVariant::Suggested, false, &t)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.installer.mounts_cache =
                        std::fs::read_to_string("/proc/mounts").unwrap_or_default();
                    this.installer.current_step = 4;
                    cx.notify();
                }))
                .into_any_element(),
        );
        (content, footer)
    }

    fn render_installer_step5(&mut self, cx: &mut Context<Self>) -> (Div, Div) {
        let t = self.tokens;
        let wiz = self.read_installer_wizard_state(cx);
        let val_res = wiz.validate(&self.installer.mounts_cache, !self.cfg.dry_run.value);
        let is_valid = val_res.is_ok();
        let simulation = self.cfg.dry_run.value;

        let val_block: AnyElement = match val_res {
            Ok(()) => notice(
                BadgeTone::Ok,
                if simulation { "Ready to simulate" } else { "Ready to install" },
                "Your choices passed validation. Check the drive name before you confirm.",
                None,
                &t,
            )
            .into_any_element(),
            Err(errs) => notice(
                BadgeTone::Err,
                "Fix these issues before installing",
                errs.into_iter()
                    .map(|e| format!("• {}", e))
                    .collect::<Vec<_>>()
                    .join("\n"),
                None,
                &t,
            )
            .into_any_element(),
        };

        let summary_rows = [
            ("disk", "Target drive", wiz.disk.clone(), 1usize),
            (
                "package", "Edition",
                if wiz.edition == "origin" {
                    "StrataOS Origin".to_string()
                } else {
                    "StrataOS Standard".to_string()
                },
                3usize,
            ),
            (
                "lock", "Disk encryption",
                if wiz.encryption {
                    if wiz.use_login_pw_for_luks {
                        "LUKS2 enabled (same as login password)".to_string()
                    } else {
                        "LUKS2 enabled (dedicated passphrase)".to_string()
                    }
                } else {
                    "Disabled (plain Btrfs)".to_string()
                },
                1,
            ),
            (
                "user", "Computer / account",
                format!("{} / {}", wiz.hostname, wiz.username),
                2,
            ),
            (
                "globe", "Region and keyboard",
                format!(
                    "{} · keymap {} · {}",
                    wiz.locale, wiz.keyboard_layout, wiz.timezone
                ),
                2,
            ),
            ("settings", "DNS resolver", wiz.dns_mode.clone(), 2),
            (
                "palette", "Profile, desktop, and theme",
                format!(
                    "{} · {} · {}",
                    wiz.profile,
                    desktop_label(&wiz.profile, &wiz.desktop_environment),
                    wiz.palette
                ),
                3,
            ),
            (
                "monitor", "Graphics",
                if wiz.gpus.is_empty() {
                    "Auto / framebuffer".to_string()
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
        let summary_cards: Vec<Div> = summary_rows
            .into_iter()
            .enumerate()
            .map(|(ix, (icon_name, k, v, edit_step))| {
                row(&t)
                    .child(row_icon(icon_name, BadgeTone::Muted, &t))
                    .child(row_text(k, v, &t))
                    .child(
                        btn(
                            format!("in-rev-ed-{}", ix),
                            "Edit",
                            BtnVariant::Flat,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.installer.current_step = edit_step;
                            cx.notify();
                        })),
                    )
            })
            .collect();

        let save_button = btn("in-exp", "Save setup…", BtnVariant::Regular, false, &t)
            .on_click(cx.listener(|this, _, _, cx| {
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
            }))
            .into_any_element();

        let test_plan = btn("in-dry-stage", "Test plan", BtnVariant::Regular, false, &t)
            .on_click(cx.listener(|this, _, _, cx| {
                let wiz = this.read_installer_wizard_state(cx);
                let cfg = this.cfg.clone();
                this.run_action(
                    "Validating & simulating installation plan...",
                    None,
                    false,
                    move || {
                        let mounts =
                            std::fs::read_to_string("/proc/mounts").unwrap_or_default();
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
            }))
            .into_any_element();
        let install_btn = btn_click(
            "in-go-install",
            if simulation { "Run simulation" } else { "Erase drive & install StrataOS" },
            if simulation { BtnVariant::Suggested } else { BtnVariant::DangerSolid },
            !is_valid,
            &t,
            cx.listener(|this, _, _, cx| {
                let wiz = this.read_installer_wizard_state(cx);
                let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
                if let Err(errs) = wiz.validate(&mounts, !this.cfg.dry_run.value) {
                    this.set_status(false, errs.join("\n"), cx);
                    return;
                }
                let mut target = wiz.disk.clone();
                let mut warning = "";
                if !this.cfg.dry_run.value {
                    let Some(identity) = &wiz.disk_identity else {
                        this.set_status(false, "Rescan hardware and select a drive before installing.", cx);
                        return;
                    };
                    if let Err(e) = verify_unchanged_disk(identity, wiz.disk.trim(), &mounts) {
                        this.set_status(false, e, cx);
                        return;
                    }
                    target = format!("{} · {} · {} · Serial: {}", wiz.disk,
                        identity.model.as_deref().unwrap_or("Unknown model"),
                        format_bytes_human(identity.size_bytes),
                        identity.serial.as_deref().unwrap_or("unavailable"));
                    if is_network_install_media(&mounts) {
                        warning = " Lite downloads and builds the system after erasing the drive. A network or build failure can leave it unbootable.";
                    }
                }
                let simulation = this.cfg.dry_run.value;
                if !simulation {
                    target.push_str(" (ALL DATA WILL BE ERASED)");
                }
                let plan_detail = format!(
                    "Target Drive:     {}\nTarget Root:      {}\nComputer / User:  {} / {}\nSystem Profile:   {} · {}\nColor Theme:      {}\nLUKS2 Encryption: {}\nLocalization:     {}, keymap={}, tz={}\nDNS Policy:       {}\nSimulation Mode:  {}",
                    target,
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
                    if simulation { "Confirm simulation" } else { "Confirm StrataOS installation" },
                    if simulation {
                        "Check this plan without partitioning the drive or installing StrataOS.".to_string()
                    } else {
                        format!(
                            "DESTRUCTIVE OPERATION: Erase ALL data on {} and install StrataOS 2.0?{}",
                            wiz.disk, warning
                        )
                    },
                    Some(plan_detail),
                    if simulation { "Run simulation" } else { "Erase drive & install" },
                    !simulation,
                    ConfirmAction::ExecuteInstall { wiz: Box::new(wiz) },
                    cx,
                );
            }),
        )
        .into_any_element();

        let plan_note = if simulation {
            notice(
                BadgeTone::Info,
                "Simulation mode",
                "This checks your plan without erasing a drive. A custom target folder will receive the staged configuration.",
                None,
                &t,
            )
        } else {
            notice(
                BadgeTone::Warn,
                format!("The selected drive will be erased: {}", wiz.disk),
                "This cannot be undone. Check the drive name before you confirm.",
                None,
                &t,
            )
        };

        let content = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(section_title(
                "Installation plan",
                None,
                Some(save_button),
                &t,
            ))
            .child(val_block)
            .child(plan_note)
            .child(rows_card(&t, summary_cards));
        let footer = footer_bar(
            &t,
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    btn("in-s5-back", "Back", BtnVariant::Flat, false, &t).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.installer.current_step = 3;
                            cx.notify();
                        }),
                    ),
                )
                .child(test_plan)
                .into_any_element(),
            install_btn,
        );
        (content, footer)
    }

    fn render_installer_step6(&mut self, cx: &mut Context<Self>) -> Div {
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
            ("Preflight checks, flake staging, and memory guard", 0usize, 14usize),
            ("Disk partitioning, encryption, and Btrfs subvolumes", 15, 44),
            ("User credentials, machine-id, and hardware config", 45, 57),
            ("NixOS packages and UEFI bootloader installation", 58, 95),
            ("Target verification and finalization", 96, 100),
        ];

        let mut root_col = div()
            .w_full()
            .min_w(px(0.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(16.0));

        if self.installer.job_simulation && (succeeded || failed) {
            root_col = root_col.child(status_card(
                if succeeded { "check-circle" } else { "alert" },
                if succeeded { BadgeTone::Ok } else { BadgeTone::Err },
                if succeeded { "Simulation complete" } else { "Simulation failed" },
                "Return to review to adjust your plan or exit simulation before installing.",
                Some(
                    btn("simulation-review", "Back to review", BtnVariant::Regular, false, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.installer.current_step = 4;
                            cx.notify();
                        }))
                        .into_any_element(),
                ),
                &t,
            ));
        } else if succeeded {
            let actions = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    btn("in-finish-close", "Close installer", BtnVariant::Regular, false, &t)
                        .on_click(cx.listener(|_, _, _, cx| cx.quit())),
                )
                .child(
                    btn("in-reboot", "Restart now", BtnVariant::Suggested, false, &t).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.open_confirm(
                                "Restart into StrataOS 2.0",
                                "Restart the computer now to boot your newly installed StrataOS system?",
                                Some("Remember to remove your USB or ISO installation media as soon as shutdown starts.".into()),
                                "Restart now",
                                false,
                                ConfirmAction::RebootSystem,
                                cx,
                            );
                        }),
                    ),
                )
                .into_any_element();
            root_col = root_col.child(status_card(
                "check-circle",
                BadgeTone::Ok,
                "StrataOS installed successfully",
                "StrataOS 2.0 is installed and ready to start. Restart to boot into your new system.",
                Some(actions),
                &t,
            ));
            root_col = root_col.child(rows_card(
                &t,
                vec![
                    row(&t)
                        .child(row_icon("disk", BadgeTone::Ok, &t))
                        .child(row_text(
                            "Target drive",
                            format!("{} · {}", wiz.disk, if wiz.encryption { "LUKS2 + Btrfs" } else { "GPT + Btrfs" }),
                            &t,
                        )),
                    row(&t)
                        .child(row_icon("user", BadgeTone::Ok, &t))
                        .child(row_text(
                            "Account",
                            format!("{} on {}", wiz.username, wiz.hostname),
                            &t,
                        )),
                    row(&t)
                        .child(row_icon("sliders", BadgeTone::Info, &t))
                        .child(row_text(
                            "Profile and appearance",
                            format!("{} · {}", wiz.profile, wiz.palette),
                            &t,
                        )),
                    row(&t)
                        .child(row_icon("check-circle", BadgeTone::Ok, &t))
                        .child(row_text(
                            "Bootloader",
                            "UEFI systemd-boot ready",
                            &t,
                        )),
                ],
            ));
            root_col = root_col.child(notice(
                BadgeTone::Info,
                "Next steps",
                "Restart the computer, remove your installation media when shutdown begins, then sign in with your new account. The install log is kept at /persist/var/log/strata-install.log.",
                None,
                &t,
            ));
        }

        if failed && !self.installer.job_simulation {
            let actions = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(8.0))
                .child(
                    btn("in-fail-rev", "Back to review", BtnVariant::Regular, false, &t).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.installer.current_step = 4;
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    btn(
                        "in-fail-rep",
                        "Repair existing target",
                        BtnVariant::Suggested,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let root = PathBuf::from(this.installer.target_root.read(cx).text());
                        this.open_confirm(
                            "Confirm target repair",
                            format!(
                                "Repair machine-id and re-run nixos-install bootloader setup on '{}'?",
                                root.display()
                            ),
                            None,
                            "Repair installation",
                            false,
                            ConfirmAction::RepairTarget { target_root: root },
                            cx,
                        );
                    })),
                )
                .into_any_element();
            root_col = root_col.child(status_card(
                "alert",
                BadgeTone::Err,
                "Installation did not complete",
                format!(
                    "{}\n\nIf partitioning already completed, you can resume without erasing again using Repair existing target, or go back to review your settings.",
                    self.installer.job_summary
                ),
                Some(actions),
                &t,
            ));
        }

        let mut stage_rows: Vec<Div> = Vec::new();
        let stages = if self.installer.job_simulation { &[][..] } else { &stages[..] };
        for &(title, start_p, end_p) in stages {
            let (status_label, tone, icon_name) = if succeeded || (pct >= 100 && !failed) || pct > end_p {
                ("Done", BadgeTone::Ok, "check-circle")
            } else if pct >= start_p {
                if failed {
                    ("Failed", BadgeTone::Err, "alert")
                } else if self.installer.job_active {
                    ("In progress", BadgeTone::Info, "refresh")
                } else {
                    ("Pending", BadgeTone::Muted, "clock")
                }
            } else {
                ("Pending", BadgeTone::Muted, "clock")
            };
            stage_rows.push(
                row(&t)
                    .child(row_icon(icon_name, tone, &t))
                    .child(row_text(title, "", &t))
                    .child(status_text(icon_name, status_label, tone, &t)),
            );
        }

        let progress_card = card(&t)
            .child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .p(px(16.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.fg)
                                    .child(self.installer.job_phase.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(status_badge(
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
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(t.fg_muted)
                                            .child(elapsed_str),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .text_size(px(12.0))
                            .line_height(px(17.0))
                            .text_color(t.fg_muted)
                            .child(self.installer.job_detail.clone()),
                    )
                    .child(progress_bar((pct as f32) / 100.0, None, &t)),
            )
            .children(stage_rows.into_iter().map(|r| {
                r.border_t_1().border_color(t.border)
            }))
            .child(
                        row(&t)
                            .border_t_1()
                            .border_color(t.border)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(180.0))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.fg)
                                    .child(format!(
                                        "Installation details · {} line(s)",
                                        self.installer.job_log_lines.len()
                                    )),
                            )
                            .child(
                                btn(
                                    "in-tog-log",
                                    if self.installer.show_tech_log {
                                        "Hide log"
                                    } else {
                                        "Show log"
                                    },
                                    BtnVariant::Regular,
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
                                .min_w(px(0.0))
                                .h(px(240.0))
                                .overflow_y_scroll()
                                .p(px(11.0))
                                .bg(t.view_bg)
                                .border_t_1()
                                .border_color(t.border)
                                .font_family("JetBrains Mono")
                                .text_size(px(11.0))
                                .line_height(px(17.0))
                                .text_color(t.fg_secondary)
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .when(tail.is_empty(), |d2| {
                                    d2.child(
                                        div()
                                            .text_color(t.fg_muted)
                                            .child("Waiting for installer output…"),
                                    )
                                })
                                .children(tail.into_iter().map(|ln| {
                                    div().w_full().min_w(px(0.0)).flex_shrink_0().child(ln)
                                })),
                        )
                    });

        root_col.child(progress_card)
    }
}
