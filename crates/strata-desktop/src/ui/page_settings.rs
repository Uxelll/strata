//! Workspace 12: System Configuration Studio (`settings`).

use super::design_system::{
    badge, btn, btn_click, checkbox, code_pill, kv_row, list_row, number_stepper, page_header,
    panel, section_header, toggle_switch, BadgeTone, BtnVariant,
};
use super::state::{ConfirmAction, PathTarget};
use super::StrataApp;
use crate::contract::{
    dns_modes, dns_over_tls_modes, dnssec_modes, kernels, palettes, profiles, schedulers,
    virt_types,
};
use crate::installer::detect_live_gpu_topology;
use crate::json::JsonValue;
use crate::schema::{validate_manifest, DSCP_MODES};
use crate::state::{
    apply_setup_spec, extract_setup_spec, load_manifest, load_or_default_manifest,
    save_raw_manifest_json, SystemSetupSpec,
};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};

impl StrataApp {
    pub(super) fn refresh_settings_state(&mut self, cx: &mut Context<Self>) {
        let doc = load_or_default_manifest(&self.cfg);
        let spec = extract_setup_spec(&doc);

        self.settings
            .hostname
            .update(cx, |i, cx| i.set_text(spec.hostname, cx));
        self.settings
            .username
            .update(cx, |i, cx| i.set_text(spec.username, cx));
        self.settings
            .timezone
            .update(cx, |i, cx| i.set_text(spec.timezone, cx));
        self.settings
            .locale
            .update(cx, |i, cx| i.set_text(spec.locale, cx));
        self.settings
            .kb_layout
            .update(cx, |i, cx| i.set_text(spec.keyboard_layout, cx));
        self.settings
            .kb_variant
            .update(cx, |i, cx| i.set_text(spec.keyboard_variant, cx));
        self.settings
            .kb_options
            .update(cx, |i, cx| i.set_text(spec.keyboard_options, cx));
        self.settings.profile = spec.profile;
        self.settings.palette = spec.palette;
        self.settings
            .disk
            .update(cx, |i, cx| i.set_text(spec.disk, cx));
        self.settings.encryption = spec.encryption;
        self.settings.smartd = spec.smartd;
        self.settings.tpm2_unlock = spec.tpm2_unlock;
        self.settings
            .tmpfs_root
            .update(cx, |i, cx| i.set_text(spec.tmpfs_root_size, cx));
        self.settings
            .tmpfs_tmp
            .update(cx, |i, cx| i.set_text(spec.tmpfs_tmp_size, cx));
        self.settings.zram_pct = spec.zram_percent;
        self.settings.zram_max = spec.zram_max_gib;
        self.settings.btrfs_auto_balance = spec.btrfs_auto_balance;
        self.settings.kernel = spec.kernel;
        self.settings.virt = spec.virtualization;
        self.settings.fwupd = spec.fwupd;
        self.settings.thunderbolt = spec.thunderbolt;
        self.settings.sensors = spec.sensors;
        self.settings.battery_limit = spec.battery_charge_limit.unwrap_or(0);
        self.settings.nvidia_open = spec.nvidia_open;
        self.settings.gpu_intel = spec.gpus.iter().any(|g| g == "intel");
        self.settings.gpu_amd = spec.gpus.iter().any(|g| g == "amd");
        self.settings.gpu_nvidia = spec.gpus.iter().any(|g| g == "nvidia");
        self.settings.prime_intel.update(cx, |i, cx| {
            i.set_text(spec.prime_intel.unwrap_or_default(), cx)
        });
        self.settings.prime_amd.update(cx, |i, cx| {
            i.set_text(spec.prime_amd.unwrap_or_default(), cx)
        });
        self.settings.prime_nvidia.update(cx, |i, cx| {
            i.set_text(spec.prime_nvidia.unwrap_or_default(), cx)
        });
        self.settings.dns = spec.dns;
        self.settings.dns_dot = spec.dns_over_tls;
        self.settings.dnssec = spec.dnssec;
        self.settings.mdns = spec.mdns;
        self.settings.mac_rand = spec.mac_randomization;
        self.settings.tailscale = spec.tailscale;
        self.settings.nts = spec.nts;
        self.settings.tcp_bbr = spec.tcp_bbr;
        self.settings.mtu_probe = spec.tcp_mtu_probing;
        self.settings.sqm_en = spec.sqm_enable;
        self.settings.sqm_up = spec.sqm_upload_mbit;
        self.settings.sqm_down = spec.sqm_download_mbit;
        self.settings
            .sqm_rtt
            .update(cx, |i, cx| i.set_text(spec.sqm_rtt, cx));
        self.settings.qos_en = spec.qos_enable;
        self.settings.qos_dscp = spec.qos_dscp;
        self.settings.qos_prio = spec.qos_priority;
        self.settings
            .qos_ports
            .update(cx, |i, cx| i.set_text(spec.qos_udp_ports.join(", "), cx));
        self.settings.perf_tuning = spec.perf_tuning;
        self.settings.perf_sched = spec.perf_scheduler;
        self.settings.shader_max = spec.shader_cache_max_gib;
        self.settings.nix_daemon_iso = spec.nix_daemon_isolation;
        self.settings.gamemode = spec.gamemode;
        self.settings.thermald = spec.thermald;
        self.settings.irqbalance = spec.irqbalance;
        self.settings.oomd_limit = spec.oomd_memory_pressure_limit;

        let raw_text = match load_manifest(&self.cfg.manifest_path.value) {
            Ok(d) => format!("{}\n", d.to_string_pretty()),
            Err(_) => format!("{}\n", doc.to_string_pretty()),
        };
        self.settings
            .raw_manifest
            .update(cx, |i, cx| i.set_text(raw_text, cx));
        cx.notify();
    }

    pub(super) fn render_page_settings(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;

        let tab_bar = div().flex().flex_row().flex_wrap().gap(px(8.0)).children(
            [
                (0usize, "Guided Setup"),
                (1, "Raw manifest.json"),
                (2, "Runtime Env"),
            ]
            .into_iter()
            .map(|(ix, lbl)| {
                let active = self.settings.active_tab == ix;
                btn(
                    format!("st-tab-{}", ix),
                    lbl,
                    if active {
                        BtnVariant::ChipActive
                    } else {
                        BtnVariant::ChipIdle
                    },
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.active_tab = ix;
                    cx.notify();
                }))
            }),
        );

        let body: AnyElement = match self.settings.active_tab {
            1 => panel(&t)
                .child(section_header(
                    "Raw manifest.json Editor",
                    Some("Direct JSON inspection, Schema v2 contract validation, and atomic writes"),
                    Some(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(
                                btn("st-raw-reload", "Reload", BtnVariant::Tonal, false, &t)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_settings_state(cx);
                                        this.set_status(true, "Reloaded manifest.json from disk.", cx);
                                    })),
                            )
                            .child(
                                btn("st-raw-fmt", "Validate & Format", BtnVariant::Tonal, false, &t)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let raw = this.settings.raw_manifest.read(cx).text().to_string();
                                        match JsonValue::parse(&raw) {
                                            Ok(doc) => match validate_manifest(&doc) {
                                                Ok(()) => {
                                                    this.settings.raw_manifest.update(cx, |i, cx| {
                                                        i.set_text(format!("{}\n", doc.to_string_pretty()), cx)
                                                    });
                                                    this.set_status(true, "JSON syntax and Schema v2 contract verified.", cx);
                                                }
                                                Err(errs) => this.set_status(false, format!("Schema v2 errors: {}", errs.join("; ")), cx),
                                            },
                                            Err(e) => this.set_status(false, e.to_string(), cx),
                                        }
                                    })),
                            )
                            .child(
                                btn("st-raw-save", "Save Atomically", BtnVariant::Primary, false, &t)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let cfg = this.cfg.clone();
                                        let raw = this.settings.raw_manifest.read(cx).text().to_string();
                                        this.run_save(None, move || save_raw_manifest_json(&cfg, &raw), cx);
                                    })),
                            )
                            .child(btn_click(
                                "st-raw-bak",
                                "Restore .bak",
                                BtnVariant::Danger,
                                !self
                                    .cached_shell
                                    .as_ref()
                                    .and_then(|s| s.diff.as_ref().ok())
                                    .is_some_and(|d| d.has_backup),
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    this.open_confirm(
                                        "Restore Backup Manifest",
                                        "Overwrite manifest.json with manifest.json.bak?",
                                        None,
                                        "Restore .bak",
                                        true,
                                        ConfirmAction::RestoreManifestBackup,
                                        cx,
                                    );
                                }),
                            ))
                            .into_any_element(),
                    ),
                    &t,
                ))
                .child(self.settings.raw_manifest.clone())
                .into_any_element(),
            2 => panel(&t)
                .child(section_header(
                    "Effective Runtime Paths & Environment",
                    Some("Precedence: Session Override > STRATA_* Environment > Auto-Discovered Default"),
                    Some(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(t.fg_muted)
                                    .child("Simulation (Dry-Run)"),
                            )
                            .child(toggle_switch(
                                "st-dry-run-sw",
                                self.cfg.dry_run.value,
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    let next = !this.cfg.dry_run.value;
                                    this.cfg
                                        .dry_run
                                        .set(next, strata_core::config::Origin::Override);
                                    this.set_status(
                                        true,
                                        if next {
                                            "Simulation (Dry-Run) enabled — no files or system state will be modified."
                                        } else {
                                            "Simulation (Dry-Run) disabled."
                                        },
                                        cx,
                                    );
                                }),
                            ))
                            .into_any_element(),
                    ),
                    &t,
                ))
                .children(self.cfg.entries().into_iter().map(|e| {
                    list_row(&t).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .w(px(120.0))
                                    .flex_shrink_0()
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.fg)
                                    .child(e.key),
                            )
                            .child(code_pill(e.env_var, &t))
                            .child(div().flex_1().min_w(px(180.0)).font_family("JetBrains Mono").text_size(px(11.5)).text_color(t.fg_muted).child(e.value))
                            .child(badge(e.origin.as_str(), BadgeTone::Info, &t)),
                    )
                }))
                .into_any_element(),
            _ => {
                let prof_sel = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(profiles().iter().map(|&p| {
                        let active = self.settings.profile == p;
                        let pv = p.to_string();
                        btn(format!("st-pr-{}", p), p, if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle }, false, &t)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.profile = pv.clone();
                                cx.notify();
                            }))
                    }))
                    .into_any_element();

                let pal_sel = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(palettes().iter().map(|&p| {
                        let active = self.settings.palette == p;
                        let pv = p.to_string();
                        btn(format!("st-pa-{}", p), p, if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle }, false, &t)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.palette = pv.clone();
                                cx.notify();
                            }))
                    }))
                    .into_any_element();

                let kern_sel = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(kernels().iter().map(|&k| {
                        let active = self.settings.kernel == k;
                        let kv = k.to_string();
                        btn(format!("st-kn-{}", k), k, if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle }, false, &t)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.kernel = kv.clone();
                                cx.notify();
                            }))
                    }))
                    .into_any_element();

                let virt_sel = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(virt_types().iter().map(|&v| {
                        let active = self.settings.virt == v;
                        let vv = v.to_string();
                        btn(format!("st-vt-{}", v), v, if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle }, false, &t)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.virt = vv.clone();
                                cx.notify();
                            }))
                    }))
                    .into_any_element();

                let dns_sel = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(dns_modes().iter().map(|&d| {
                        let active = self.settings.dns == d;
                        let dv = d.to_string();
                        btn(format!("st-dn-{}", d), d, if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle }, false, &t)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.dns = dv.clone();
                                cx.notify();
                            }))
                    }))
                    .into_any_element();

                let dot_sel = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(dns_over_tls_modes().iter().map(|&d| {
                        let active = self.settings.dns_dot == d;
                        let dv = d.to_string();
                        btn(format!("st-dot-{}", d), d, if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle }, false, &t)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.dns_dot = dv.clone();
                                cx.notify();
                            }))
                    }))
                    .into_any_element();

                let dnssec_sel = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(dnssec_modes().iter().map(|&d| {
                        let active = self.settings.dnssec == d;
                        let dv = d.to_string();
                        btn(format!("st-ds-{}", d), d, if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle }, false, &t)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.dnssec = dv.clone();
                                cx.notify();
                            }))
                    }))
                    .into_any_element();

                let dscp_sel = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(DSCP_MODES.iter().map(|&d| {
                        let active = self.settings.qos_dscp == d;
                        let dv = d.to_string();
                        btn(format!("st-dscp-{}", d), d, if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle }, false, &t)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.qos_dscp = dv.clone();
                                cx.notify();
                            }))
                    }))
                    .into_any_element();

                let sched_sel = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(schedulers().iter().map(|&s| {
                        let active = self.settings.perf_sched == s;
                        let sv = s.to_string();
                        btn(format!("st-sc-{}", s), s, if active { BtnVariant::ChipActive } else { BtnVariant::ChipIdle }, false, &t)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.perf_sched = sv.clone();
                                cx.notify();
                            }))
                    }))
                    .into_any_element();

                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(
                                btn("st-save-setup", "Validate & Save Setup", BtnVariant::Primary, false, &t)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let cfg = this.cfg.clone();
                                        let mut gpus = Vec::new();
                                        if this.settings.gpu_intel { gpus.push("intel".into()); }
                                        if this.settings.gpu_amd { gpus.push("amd".into()); }
                                        if this.settings.gpu_nvidia { gpus.push("nvidia".into()); }
                                        let opt = |s: &str| {
                                            let tr = s.trim();
                                            if tr.is_empty() { None } else { Some(tr.to_string()) }
                                        };
                                        let ports: Vec<String> = this.settings.qos_ports.read(cx).text()
                                            .split(|c: char| c == ',' || c.is_whitespace())
                                            .map(|x| x.trim().to_string())
                                            .filter(|x| !x.is_empty())
                                            .collect();
                                        let spec = SystemSetupSpec {
                                            hostname: this.settings.hostname.read(cx).text().to_string(),
                                            username: this.settings.username.read(cx).text().to_string(),
                                            timezone: this.settings.timezone.read(cx).text().to_string(),
                                            locale: this.settings.locale.read(cx).text().to_string(),
                                            keyboard_layout: this.settings.kb_layout.read(cx).text().to_string(),
                                            keyboard_variant: this.settings.kb_variant.read(cx).text().to_string(),
                                            keyboard_options: this.settings.kb_options.read(cx).text().to_string(),
                                            profile: this.settings.profile.clone(),
                                            palette: this.settings.palette.clone(),
                                            disk: this.settings.disk.read(cx).text().to_string(),
                                            encryption: this.settings.encryption,
                                            smartd: this.settings.smartd,
                                            tpm2_unlock: this.settings.tpm2_unlock,
                                            tmpfs_root_size: this.settings.tmpfs_root.read(cx).text().to_string(),
                                            tmpfs_tmp_size: this.settings.tmpfs_tmp.read(cx).text().to_string(),
                                            zram_percent: this.settings.zram_pct,
                                            zram_max_gib: this.settings.zram_max,
                                            btrfs_auto_balance: this.settings.btrfs_auto_balance,
                                            kernel: this.settings.kernel.clone(),
                                            virtualization: this.settings.virt.clone(),
                                            fwupd: this.settings.fwupd,
                                            thunderbolt: this.settings.thunderbolt,
                                            sensors: this.settings.sensors,
                                            battery_charge_limit: (this.settings.battery_limit > 0).then_some(this.settings.battery_limit),
                                            nvidia_open: this.settings.nvidia_open,
                                            gpus,
                                            prime_intel: opt(this.settings.prime_intel.read(cx).text()),
                                            prime_amd: opt(this.settings.prime_amd.read(cx).text()),
                                            prime_nvidia: opt(this.settings.prime_nvidia.read(cx).text()),
                                            dns: this.settings.dns.clone(),
                                            dns_over_tls: this.settings.dns_dot.clone(),
                                            dnssec: this.settings.dnssec.clone(),
                                            mdns: this.settings.mdns,
                                            mac_randomization: this.settings.mac_rand,
                                            tailscale: this.settings.tailscale,
                                            nts: this.settings.nts,
                                            tcp_bbr: this.settings.tcp_bbr,
                                            tcp_mtu_probing: this.settings.mtu_probe,
                                            sqm_enable: this.settings.sqm_en,
                                            sqm_upload_mbit: this.settings.sqm_up,
                                            sqm_download_mbit: this.settings.sqm_down,
                                            sqm_rtt: this.settings.sqm_rtt.read(cx).text().to_string(),
                                            qos_enable: this.settings.qos_en,
                                            qos_dscp: this.settings.qos_dscp.clone(),
                                            qos_priority: this.settings.qos_prio,
                                            qos_udp_ports: ports,
                                            perf_tuning: this.settings.perf_tuning,
                                            perf_scheduler: this.settings.perf_sched.clone(),
                                            shader_cache_max_gib: this.settings.shader_max,
                                            nix_daemon_isolation: this.settings.nix_daemon_iso,
                                            gamemode: this.settings.gamemode,
                                            thermald: this.settings.thermald,
                                            irqbalance: this.settings.irqbalance,
                                            oomd_memory_pressure_limit: this.settings.oomd_limit,
                                        };
                                        this.run_save(None, move || apply_setup_spec(&cfg, &spec), cx);
                                    })),
                            )
                            .child(
                                btn("st-imp-json", "Import JSON...", BtnVariant::Tonal, false, &t)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.prompt_open_path("Import Schema v2 Manifest JSON", PathTarget::ImportManifest, cx);
                                    })),
                            )
                            .child(
                                btn("st-exp-json", "Export JSON...", BtnVariant::Tonal, false, &t)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.prompt_save_path("Export Schema v2 Manifest JSON", "strata-manifest.json", PathTarget::ExportManifest, cx);
                                    })),
                            )
                            .child(
                                btn("st-det-gpu", "Auto-Detect GPUs & PRIME", BtnVariant::Tonal, false, &t)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let (gpus, prime) = detect_live_gpu_topology();
                                        this.settings.gpu_intel = gpus.iter().any(|g| g == "intel");
                                        this.settings.gpu_amd = gpus.iter().any(|g| g == "amd");
                                        this.settings.gpu_nvidia = gpus.iter().any(|g| g == "nvidia");
                                        let p_str = |k: &str| {
                                            prime.as_ref().and_then(|o| o.get(k)).and_then(|v| v.as_str()).unwrap_or("").to_string()
                                        };
                                        this.settings.prime_intel.update(cx, |i, cx| i.set_text(p_str("intelBusId"), cx));
                                        this.settings.prime_amd.update(cx, |i, cx| i.set_text(p_str("amdgpuBusId"), cx));
                                        this.settings.prime_nvidia.update(cx, |i, cx| i.set_text(p_str("nvidiaBusId"), cx));
                                        this.set_status(
                                            true,
                                            format!(
                                                "Detected PCI GPUs: {}",
                                                if gpus.is_empty() { "none / framebuffer".into() } else { gpus.join(", ") }
                                            ),
                                            cx,
                                        );
                                    })),
                            ),
                    )
                    .child(
                        panel(&t)
                            .child(section_header("Identity, Localization & Role", None, None, &t))
                            .child(kv_row("Hostname", self.settings.hostname.clone().into_any_element(), &t))
                            .child(kv_row("Primary Username", self.settings.username.clone().into_any_element(), &t))
                            .child(kv_row("Timezone (IANA)", self.settings.timezone.clone().into_any_element(), &t))
                            .child(kv_row("Locale", self.settings.locale.clone().into_any_element(), &t))
                            .child(kv_row("Keyboard Layout", self.settings.kb_layout.clone().into_any_element(), &t))
                            .child(kv_row("Keyboard Variant", self.settings.kb_variant.clone().into_any_element(), &t))
                            .child(kv_row("Keyboard Options", self.settings.kb_options.clone().into_any_element(), &t))
                            .child(kv_row("Hardware Profile", prof_sel, &t))
                            .child(kv_row("Design Palette", pal_sel, &t)),
                    )
                    .child(
                        panel(&t)
                            .child(section_header(
                                "Storage, Hardware, Zram & Kernel",
                                None,
                                Some(
                                    btn("st-tog-sto", if self.settings.show_storage_sec { "Collapse" } else { "Expand" }, BtnVariant::Secondary, false, &t)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.show_storage_sec = !this.settings.show_storage_sec;
                                            cx.notify();
                                        }))
                                        .into_any_element(),
                                ),
                                &t,
                            ))
                            .when(self.settings.show_storage_sec, |d| {
                                d.child(kv_row("Storage Disk (/dev/...)", self.settings.disk.clone().into_any_element(), &t))
                                    .child(kv_row("LUKS2 Encryption", toggle_switch("st-enc", self.settings.encryption, &t, cx.listener(|this, _, _, cx| { this.settings.encryption = !this.settings.encryption; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("S.M.A.R.T. Health Monitor", toggle_switch("st-sma", self.settings.smartd, &t, cx.listener(|this, _, _, cx| { this.settings.smartd = !this.settings.smartd; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("TPM 2.0 LUKS2 Unlock", toggle_switch("st-tpm", self.settings.tpm2_unlock, &t, cx.listener(|this, _, _, cx| { this.settings.tpm2_unlock = !this.settings.tpm2_unlock; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("tmpfs / Size", self.settings.tmpfs_root.clone().into_any_element(), &t))
                                    .child(kv_row("tmpfs /tmp Size", self.settings.tmpfs_tmp.clone().into_any_element(), &t))
                                    .child(kv_row("Zram % of RAM", number_stepper("st-zp", self.settings.zram_pct, "%", &t, cx.listener(|this, _, _, cx| { this.settings.zram_pct = (this.settings.zram_pct - 5).max(10); cx.notify(); }), cx.listener(|this, _, _, cx| { this.settings.zram_pct = (this.settings.zram_pct + 5).min(200); cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("Zram Max (GiB)", number_stepper("st-zm", self.settings.zram_max, "GiB", &t, cx.listener(|this, _, _, cx| { this.settings.zram_max = (this.settings.zram_max - 1).max(1); cx.notify(); }), cx.listener(|this, _, _, cx| { this.settings.zram_max = (this.settings.zram_max + 1).min(128); cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("Btrfs Weekly Balance", toggle_switch("st-bal", self.settings.btrfs_auto_balance, &t, cx.listener(|this, _, _, cx| { this.settings.btrfs_auto_balance = !this.settings.btrfs_auto_balance; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("Kernel Track", kern_sel, &t))
                                    .child(kv_row("Virtualization Guest", virt_sel, &t))
                                    .child(kv_row("fwupd Firmware Updates", toggle_switch("st-fwu", self.settings.fwupd, &t, cx.listener(|this, _, _, cx| { this.settings.fwupd = !this.settings.fwupd; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("Thunderbolt / USB4 (bolt)", toggle_switch("st-tb", self.settings.thunderbolt, &t, cx.listener(|this, _, _, cx| { this.settings.thunderbolt = !this.settings.thunderbolt; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("IIO Sensors", toggle_switch("st-sen", self.settings.sensors, &t, cx.listener(|this, _, _, cx| { this.settings.sensors = !this.settings.sensors; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("Battery Charge Limit (0=off)", number_stepper("st-bat", self.settings.battery_limit, "%", &t, cx.listener(|this, _, _, cx| { this.settings.battery_limit = (this.settings.battery_limit - 5).max(0); cx.notify(); }), cx.listener(|this, _, _, cx| { this.settings.battery_limit = (this.settings.battery_limit + 5).min(100); cx.notify(); })).into_any_element(), &t))
                            }),
                    )
                    .child(
                        panel(&t)
                            .child(section_header(
                                "Graphics & Hybrid PRIME Bus IDs",
                                None,
                                Some(
                                    btn("st-tog-gpu", if self.settings.show_gpu_sec { "Collapse" } else { "Expand" }, BtnVariant::Secondary, false, &t)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.show_gpu_sec = !this.settings.show_gpu_sec;
                                            cx.notify();
                                        }))
                                        .into_any_element(),
                                ),
                                &t,
                            ))
                            .when(self.settings.show_gpu_sec, |d| {
                                d.child(kv_row(
                                    "GPU Vendors",
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .gap(px(12.0))
                                        .child(checkbox("st-g-i", self.settings.gpu_intel, "intel", &t, cx.listener(|this, _, _, cx| { this.settings.gpu_intel = !this.settings.gpu_intel; cx.notify(); })))
                                        .child(checkbox("st-g-a", self.settings.gpu_amd, "amd", &t, cx.listener(|this, _, _, cx| { this.settings.gpu_amd = !this.settings.gpu_amd; cx.notify(); })))
                                        .child(checkbox("st-g-n", self.settings.gpu_nvidia, "nvidia", &t, cx.listener(|this, _, _, cx| { this.settings.gpu_nvidia = !this.settings.gpu_nvidia; cx.notify(); })))
                                        .into_any_element(),
                                    &t,
                                ))
                                .child(kv_row("NVIDIA Open Modules", toggle_switch("st-nvo", self.settings.nvidia_open, &t, cx.listener(|this, _, _, cx| { this.settings.nvidia_open = !this.settings.nvidia_open; cx.notify(); })).into_any_element(), &t))
                                .child(kv_row("PRIME intelBusId", self.settings.prime_intel.clone().into_any_element(), &t))
                                .child(kv_row("PRIME amdgpuBusId", self.settings.prime_amd.clone().into_any_element(), &t))
                                .child(kv_row("PRIME nvidiaBusId", self.settings.prime_nvidia.clone().into_any_element(), &t))
                            }),
                    )
                    .child(
                        panel(&t)
                            .child(section_header(
                                "Network, CAKE SQM, DSCP QoS & Scheduler",
                                None,
                                Some(
                                    btn("st-tog-net", if self.settings.show_net_sec { "Collapse" } else { "Expand" }, BtnVariant::Secondary, false, &t)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.show_net_sec = !this.settings.show_net_sec;
                                            cx.notify();
                                        }))
                                        .into_any_element(),
                                ),
                                &t,
                            ))
                            .when(self.settings.show_net_sec, |d| {
                                d.child(kv_row("DNS Privacy Mode", dns_sel, &t))
                                    .child(kv_row("DNS-over-TLS", dot_sel, &t))
                                    .child(kv_row("DNSSEC Policy", dnssec_sel, &t))
                                    .child(kv_row("mDNS Discovery", toggle_switch("st-mdns", self.settings.mdns, &t, cx.listener(|this, _, _, cx| { this.settings.mdns = !this.settings.mdns; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("Wi-Fi MAC Randomization", toggle_switch("st-mac", self.settings.mac_rand, &t, cx.listener(|this, _, _, cx| { this.settings.mac_rand = !this.settings.mac_rand; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("Tailscale Mesh VPN", toggle_switch("st-ts", self.settings.tailscale, &t, cx.listener(|this, _, _, cx| { this.settings.tailscale = !this.settings.tailscale; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("Chrony NTS Time Sync", toggle_switch("st-nts", self.settings.nts, &t, cx.listener(|this, _, _, cx| { this.settings.nts = !this.settings.nts; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("TCP BBR Control", toggle_switch("st-bbr", self.settings.tcp_bbr, &t, cx.listener(|this, _, _, cx| { this.settings.tcp_bbr = !this.settings.tcp_bbr; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("TCP MTU Probing", toggle_switch("st-mtu", self.settings.mtu_probe, &t, cx.listener(|this, _, _, cx| { this.settings.mtu_probe = !this.settings.mtu_probe; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("CAKE SQM Enable", toggle_switch("st-sqm", self.settings.sqm_en, &t, cx.listener(|this, _, _, cx| { this.settings.sqm_en = !this.settings.sqm_en; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("SQM Upload (Mbit/s)", number_stepper("st-squp", self.settings.sqm_up, "Mb", &t, cx.listener(|this, _, _, cx| { this.settings.sqm_up = (this.settings.sqm_up - 5).max(1); cx.notify(); }), cx.listener(|this, _, _, cx| { this.settings.sqm_up = (this.settings.sqm_up + 5).min(10000); cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("SQM Download (Mbit/s)", number_stepper("st-sqdn", self.settings.sqm_down, "Mb", &t, cx.listener(|this, _, _, cx| { this.settings.sqm_down = (this.settings.sqm_down - 10).max(0); cx.notify(); }), cx.listener(|this, _, _, cx| { this.settings.sqm_down = (this.settings.sqm_down + 10).min(10000); cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("SQM Target RTT", self.settings.sqm_rtt.clone().into_any_element(), &t))
                                    .child(kv_row("Interactive UDP QoS", toggle_switch("st-qosen", self.settings.qos_en, &t, cx.listener(|this, _, _, cx| { this.settings.qos_en = !this.settings.qos_en; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("QoS DSCP Class", dscp_sel, &t))
                                    .child(kv_row("QoS WMM Priority (0-7)", number_stepper("st-qpr", self.settings.qos_prio, "", &t, cx.listener(|this, _, _, cx| { this.settings.qos_prio = (this.settings.qos_prio - 1).max(0); cx.notify(); }), cx.listener(|this, _, _, cx| { this.settings.qos_prio = (this.settings.qos_prio + 1).min(7); cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("QoS UDP Ports", self.settings.qos_ports.clone().into_any_element(), &t))
                                    .child(kv_row("Performance Tuning", toggle_switch("st-ptun", self.settings.perf_tuning, &t, cx.listener(|this, _, _, cx| { this.settings.perf_tuning = !this.settings.perf_tuning; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("sched_ext Scheduler", sched_sel, &t))
                                    .child(kv_row("Shader Cache Max (GiB)", number_stepper("st-shmax", self.settings.shader_max, "GiB", &t, cx.listener(|this, _, _, cx| { this.settings.shader_max = (this.settings.shader_max - 1).max(1); cx.notify(); }), cx.listener(|this, _, _, cx| { this.settings.shader_max = (this.settings.shader_max + 1).min(64); cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("Nix Daemon Isolation", toggle_switch("st-nixiso", self.settings.nix_daemon_iso, &t, cx.listener(|this, _, _, cx| { this.settings.nix_daemon_iso = !this.settings.nix_daemon_iso; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("Feral GameMode", toggle_switch("st-gm", self.settings.gamemode, &t, cx.listener(|this, _, _, cx| { this.settings.gamemode = !this.settings.gamemode; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("Intel Thermald", toggle_switch("st-th", self.settings.thermald, &t, cx.listener(|this, _, _, cx| { this.settings.thermald = !this.settings.thermald; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("IRQ Balance", toggle_switch("st-irq", self.settings.irqbalance, &t, cx.listener(|this, _, _, cx| { this.settings.irqbalance = !this.settings.irqbalance; cx.notify(); })).into_any_element(), &t))
                                    .child(kv_row("OOMD PSI Limit (%)", number_stepper("st-oomd", self.settings.oomd_limit, "%", &t, cx.listener(|this, _, _, cx| { this.settings.oomd_limit = (this.settings.oomd_limit - 5).max(50); cx.notify(); }), cx.listener(|this, _, _, cx| { this.settings.oomd_limit = (this.settings.oomd_limit + 5).min(95); cx.notify(); })).into_any_element(), &t))
                            }),
                    )
                    .into_any_element()
            }
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "System Configuration Studio",
                "Structured Schema v2 setup with progressive disclosure, raw manifest.json editor, and runtime environment provenance.",
                Some(tab_bar.into_any_element()),
                &t,
            ))
            .child(body)
            .into_any_element()
    }
}
