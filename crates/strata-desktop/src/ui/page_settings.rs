//! Workspace 12: System Configuration Studio (`settings`).

use super::design_system::{
    btn, btn_click, card, checkbox_row, row, row_icon, row_text, rows_card, section_title,
    segment, segmented_bar, status_text, stepper, switch, BadgeTone, BtnVariant,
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
use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, Window};

fn field_box(label: &str, control: AnyElement, t: &crate::theme::DesignTokens) -> Div {
    div()
        .flex_1()
        .min_w(px(220.0))
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.fg_secondary)
                .child(label.to_string()),
        )
        .child(control)
}

fn pair_row(left: Div, right: Div) -> Div {
    div()
        .w_full()
        .min_w(px(0.0))
        .flex()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap(px(12.0))
        .child(left)
        .child(right)
}

fn single_field(label: &str, control: AnyElement, t: &crate::theme::DesignTokens) -> Div {
    div().w_full().min_w(px(0.0)).child(field_box(label, control, t))
}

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

        macro_rules! select_bar {
            ($field:ident, $prefix:expr, $items:expr) => {{
                let mut bar = segmented_bar(&t);
                for &value in $items {
                    let active = self.settings.$field == value;
                    let next = value.to_string();
                    bar = bar.child(
                        segment(format!("{}-{}", $prefix, value), value, active, &t).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.settings.$field = next.clone();
                                cx.notify();
                            }),
                        ),
                    );
                }
                bar
            }};
        }

        macro_rules! toggle_row {
            ($id:expr, $icon:expr, $title:expr, $sub:expr, $field:ident) => {
                row(&t)
                    .child(row_icon($icon, BadgeTone::Muted, &t))
                    .child(row_text($title, $sub, &t))
                    .child(switch(
                        $id,
                        self.settings.$field,
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.settings.$field = !this.settings.$field;
                            cx.notify();
                        }),
                    ))
            };
        }

        let tab_bar = {
            let mut bar = segmented_bar(&t);
            for (ix, label) in [
                (0usize, "Device"),
                (1, "Storage"),
                (2, "Graphics"),
                (3, "Network"),
                (4, "Performance"),
                (5, "Manifest"),
                (6, "Environment"),
            ] {
                let active = self.settings.active_tab == ix;
                bar = bar.child(
                    segment(format!("st-tab-{}", ix), label, active, &t).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.settings.active_tab = ix;
                            cx.notify();
                        }),
                    ),
                );
            }
            bar
        };

        let save_setup = btn("st-save-setup", "Check and save", BtnVariant::Suggested, false, &t)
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
                    battery_charge_limit: (this.settings.battery_limit > 0)
                        .then_some(this.settings.battery_limit),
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
            }));

        let import_btn = btn("st-imp-json", "Import JSON…", BtnVariant::Regular, false, &t)
            .on_click(cx.listener(|this, _, _, cx| {
                this.prompt_open_path(
                    "Import Schema v2 Manifest JSON",
                    PathTarget::ImportManifest,
                    cx,
                );
            }));
        let export_btn = btn("st-exp-json", "Export JSON…", BtnVariant::Regular, false, &t)
            .on_click(cx.listener(|this, _, _, cx| {
                this.prompt_save_path(
                    "Export Schema v2 Manifest JSON",
                    "strata-manifest.json",
                    PathTarget::ExportManifest,
                    cx,
                );
            }));
        let detect_btn = btn(
            "st-det-gpu",
            "Detect GPUs & PRIME",
            BtnVariant::Flat,
            false,
            &t,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            let (gpus, prime) = detect_live_gpu_topology();
            this.settings.gpu_intel = gpus.iter().any(|g| g == "intel");
            this.settings.gpu_amd = gpus.iter().any(|g| g == "amd");
            this.settings.gpu_nvidia = gpus.iter().any(|g| g == "nvidia");
            let p_str = |k: &str| {
                prime
                    .as_ref()
                    .and_then(|o| o.get(k))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            this.settings
                .prime_intel
                .update(cx, |i, cx| i.set_text(p_str("intelBusId"), cx));
            this.settings
                .prime_amd
                .update(cx, |i, cx| i.set_text(p_str("amdgpuBusId"), cx));
            this.settings
                .prime_nvidia
                .update(cx, |i, cx| i.set_text(p_str("nvidiaBusId"), cx));
            this.set_status(
                true,
                format!(
                    "Detected PCI GPUs: {}",
                    if gpus.is_empty() {
                        "none / framebuffer".into()
                    } else {
                        gpus.join(", ")
                    }
                ),
                cx,
            );
        }));

        let toolbar = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(save_setup)
            .child(import_btn)
            .child(export_btn)
            .child(detect_btn);

        let body: AnyElement = match self.settings.active_tab {
            1 => {
                // Storage and memory.
                let disk_card = rows_card(
                    &t,
                    vec![
                        single_field(
                            "Storage disk (/dev/…)",
                            self.settings.disk.clone().into_any_element(),
                            &t,
                        )
                        .px(px(14.0))
                        .py(px(10.0)),
                        pair_row(
                            field_box(
                                "tmpfs / size",
                                self.settings.tmpfs_root.clone().into_any_element(),
                                &t,
                            ),
                            field_box(
                                "tmpfs /tmp size",
                                self.settings.tmpfs_tmp.clone().into_any_element(),
                                &t,
                            ),
                        )
                        .px(px(14.0))
                        .py(px(10.0)),
                        toggle_row!(
                            "st-enc",
                            "lock",
                            "LUKS2 encryption",
                            "Encrypt the storage disk",
                            encryption
                        ),
                        toggle_row!(
                            "st-sma",
                            "disk",
                            "S.M.A.R.T. health monitor",
                            "Watch drive health and report failures",
                            smartd
                        ),
                        toggle_row!(
                            "st-tpm",
                            "key",
                            "TPM 2.0 unlock",
                            "Allow a trusted platform module to unlock LUKS2",
                            tpm2_unlock
                        ),
                        toggle_row!(
                            "st-bal",
                            "archive",
                            "Weekly Btrfs balance",
                            "Balance Btrfs chunks every week",
                            btrfs_auto_balance
                        ),
                        toggle_row!(
                            "st-fwu",
                            "download",
                            "fwupd firmware updates",
                            "Check for firmware updates with fwupd",
                            fwupd
                        ),
                        toggle_row!(
                            "st-tb",
                            "cpu",
                            "Thunderbolt / USB4 (bolt)",
                            "Authorize Thunderbolt and USB4 devices",
                            thunderbolt
                        ),
                        toggle_row!(
                            "st-sen",
                            "activity",
                            "IIO sensors",
                            "Expose accelerometer, light, and other sensors",
                            sensors
                        ),
                    ],
                );
                let memory_card = rows_card(
                    &t,
                    vec![
                        row(&t)
                            .child(row_icon("cpu", BadgeTone::Muted, &t))
                            .child(row_text(
                                "Zram swap",
                                "Compressed swap stored in memory",
                                &t,
                            ))
                            .child(stepper(
                                "st-zp",
                                self.settings.zram_pct,
                                "%",
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.zram_pct = (this.settings.zram_pct - 5).max(10);
                                    cx.notify();
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.settings.zram_pct =
                                        (this.settings.zram_pct + 5).min(200);
                                    cx.notify();
                                }),
                            )),
                        row(&t)
                            .child(row_icon("cpu", BadgeTone::Muted, &t))
                            .child(row_text(
                                "Zram maximum",
                                "Upper limit for compressed swap",
                                &t,
                            ))
                            .child(stepper(
                                "st-zm",
                                self.settings.zram_max,
                                "GiB",
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.zram_max = (this.settings.zram_max - 1).max(1);
                                    cx.notify();
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.settings.zram_max =
                                        (this.settings.zram_max + 1).min(128);
                                    cx.notify();
                                }),
                            )),
                        row(&t)
                            .child(row_icon("power", BadgeTone::Muted, &t))
                            .child(row_text(
                                "Battery charge limit",
                                "Stop charging at a chosen level; 0 disables the limit",
                                &t,
                            ))
                            .child(stepper(
                                "st-bat",
                                self.settings.battery_limit,
                                "%",
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.battery_limit =
                                        (this.settings.battery_limit - 5).max(0);
                                    cx.notify();
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.settings.battery_limit =
                                        (this.settings.battery_limit + 5).min(100);
                                    cx.notify();
                                }),
                            )),
                    ],
                );
                let system_card = rows_card(
                    &t,
                    vec![
                        row(&t)
                            .child(row_icon("cpu", BadgeTone::Muted, &t))
                            .child(row_text(
                                "Kernel track",
                                "Choose the kernel branch to track",
                                &t,
                            ))
                            .child(select_bar!(kernel, "st-kn", kernels())),
                        row(&t)
                            .child(row_icon("apps", BadgeTone::Muted, &t))
                            .child(row_text(
                                "Virtualization guest",
                                "Enable support for running virtual machines",
                                &t,
                            ))
                            .child(select_bar!(virt, "st-vt", virt_types())),
                    ],
                );
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(
                        section_title(
                            "Storage and hardware",
                            Some("Disk layout, memory, kernel, and firmware"),
                            None,
                            &t,
                        )
                        .child(disk_card),
                    )
                    .child(
                        section_title("Memory and power", None, None, &t)
                            .child(memory_card),
                    )
                    .child(
                        section_title("Kernel and virtualization", None, None, &t)
                            .child(system_card),
                    )
                    .into_any_element()
            }
            2 => {
                // Graphics.
                let gpu_select = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(14.0))
                    .child(checkbox_row(
                        "st-g-i",
                        self.settings.gpu_intel,
                        "Intel",
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.settings.gpu_intel = !this.settings.gpu_intel;
                            cx.notify();
                        }),
                    ))
                    .child(checkbox_row(
                        "st-g-a",
                        self.settings.gpu_amd,
                        "AMD",
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.settings.gpu_amd = !this.settings.gpu_amd;
                            cx.notify();
                        }),
                    ))
                    .child(checkbox_row(
                        "st-g-n",
                        self.settings.gpu_nvidia,
                        "NVIDIA",
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.settings.gpu_nvidia = !this.settings.gpu_nvidia;
                            cx.notify();
                        }),
                    ));
                let cards = rows_card(
                    &t,
                    vec![
                        row(&t)
                            .child(row_icon("monitor", BadgeTone::Muted, &t))
                            .child(row_text(
                                "GPU vendors",
                                "Hardware enabled in the graphics configuration",
                                &t,
                            ))
                            .child(gpu_select),
                        toggle_row!(
                            "st-nvo",
                            "download",
                            "NVIDIA open kernel modules",
                            "Use open modules when NVIDIA hardware is present",
                            nvidia_open
                        ),
                    ],
                );
                let prime_card = rows_card(
                    &t,
                    vec![
                        single_field(
                            "PRIME intelBusId",
                            self.settings.prime_intel.clone().into_any_element(),
                            &t,
                        )
                        .px(px(14.0))
                        .py(px(10.0)),
                        single_field(
                            "PRIME amdgpuBusId",
                            self.settings.prime_amd.clone().into_any_element(),
                            &t,
                        )
                        .px(px(14.0))
                        .py(px(10.0)),
                        single_field(
                            "PRIME nvidiaBusId",
                            self.settings.prime_nvidia.clone().into_any_element(),
                            &t,
                        )
                        .px(px(14.0))
                        .py(px(10.0)),
                    ],
                );
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(
                        section_title(
                            "Graphics hardware",
                            Some("Use Detect GPUs & PRIME above to fill these values from this device"),
                            None,
                            &t,
                        )
                        .child(cards),
                    )
                    .child(
                        section_title("Hybrid PRIME", Some("Optional PCI bus identifiers"), None, &t)
                            .child(prime_card),
                    )
                    .into_any_element()
            }
            3 => {
                // Network, QoS, and performance.
                let dns_card = rows_card(
                    &t,
                    vec![
                        row(&t)
                            .child(row_icon("globe", BadgeTone::Muted, &t))
                            .child(row_text("DNS resolver", "How names are resolved", &t))
                            .child(select_bar!(dns, "st-dn", dns_modes())),
                        row(&t)
                            .child(row_icon("lock", BadgeTone::Muted, &t))
                            .child(row_text("DNS-over-TLS", "Encrypt DNS queries", &t))
                            .child(select_bar!(dns_dot, "st-dot", dns_over_tls_modes())),
                        row(&t)
                            .child(row_icon("shield", BadgeTone::Muted, &t))
                            .child(row_text("DNSSEC policy", "Validate DNS responses when possible", &t))
                            .child(select_bar!(dnssec, "st-ds", dnssec_modes())),
                        toggle_row!("st-mdns", "globe", "mDNS discovery", "Advertise and find services on the local network", mdns),
                        toggle_row!("st-mac", "globe", "Wi-Fi MAC randomization", "Use a different address per network", mac_rand),
                        toggle_row!("st-ts", "globe", "Tailscale mesh VPN", "Connect this device to your tailnet", tailscale),
                        toggle_row!("st-nts", "clock", "Chrony NTS time sync", "Use authenticated network time", nts),
                        toggle_row!("st-bbr", "activity", "TCP BBR congestion control", "Improve throughput on lossy connections", tcp_bbr),
                        toggle_row!("st-mtu", "activity", "TCP MTU probing", "Discover the largest usable packet size", mtu_probe),
                    ],
                );
                let shaping_card = rows_card(
                    &t,
                    vec![
                        toggle_row!("st-sqm", "activity", "CAKE smart queue", "Reduce bufferbloat on this connection", sqm_en),
                        row(&t)
                            .child(row_icon("download", BadgeTone::Muted, &t))
                            .child(row_text("Upload bandwidth", "Measured upload speed in Mbit/s", &t))
                            .child(stepper(
                                "st-squp",
                                self.settings.sqm_up,
                                "Mb",
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.sqm_up = (this.settings.sqm_up - 5).max(1);
                                    cx.notify();
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.settings.sqm_up = (this.settings.sqm_up + 5).min(10000);
                                    cx.notify();
                                }),
                            )),
                        row(&t)
                            .child(row_icon("download", BadgeTone::Muted, &t))
                            .child(row_text("Download bandwidth", "Measured download speed in Mbit/s", &t))
                            .child(stepper(
                                "st-sqdn",
                                self.settings.sqm_down,
                                "Mb",
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.sqm_down = (this.settings.sqm_down - 10).max(0);
                                    cx.notify();
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.settings.sqm_down =
                                        (this.settings.sqm_down + 10).min(10000);
                                    cx.notify();
                                }),
                            )),
                        single_field(
                            "SQM target RTT",
                            self.settings.sqm_rtt.clone().into_any_element(),
                            &t,
                        )
                        .px(px(14.0))
                        .py(px(10.0)),
                        toggle_row!("st-qosen", "activity", "Interactive UDP QoS", "Prioritize voice and game traffic", qos_en),
                        row(&t)
                            .child(row_icon("activity", BadgeTone::Muted, &t))
                            .child(row_text("QoS DSCP class", "DSCP marking for interactive traffic", &t))
                            .child(select_bar!(qos_dscp, "st-dscp", DSCP_MODES)),
                        row(&t)
                            .child(row_icon("activity", BadgeTone::Muted, &t))
                            .child(row_text("QoS WMM priority", "Wireless priority from 0 to 7", &t))
                            .child(stepper(
                                "st-qpr",
                                self.settings.qos_prio,
                                "",
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.qos_prio = (this.settings.qos_prio - 1).max(0);
                                    cx.notify();
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.settings.qos_prio =
                                        (this.settings.qos_prio + 1).min(7);
                                    cx.notify();
                                }),
                            )),
                        single_field(
                            "QoS UDP ports",
                            self.settings.qos_ports.clone().into_any_element(),
                            &t,
                        )
                        .px(px(14.0))
                        .py(px(10.0)),
                    ],
                );
                let tuning_card = rows_card(
                    &t,
                    vec![
                        toggle_row!("st-ptun", "activity", "Performance tuning", "Apply profile-aware kernel and scheduler defaults", perf_tuning),
                        row(&t)
                            .child(row_icon("sliders", BadgeTone::Muted, &t))
                            .child(row_text("sched_ext scheduler", "Scheduler used when performance tuning is active", &t))
                            .child(select_bar!(perf_sched, "st-sc", schedulers())),
                        row(&t)
                            .child(row_icon("store", BadgeTone::Muted, &t))
                            .child(row_text("Shader cache maximum", "Maximum disk space for compiled shaders", &t))
                            .child(stepper(
                                "st-shmax",
                                self.settings.shader_max,
                                "GiB",
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.shader_max = (this.settings.shader_max - 1).max(1);
                                    cx.notify();
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.settings.shader_max =
                                        (this.settings.shader_max + 1).min(64);
                                    cx.notify();
                                }),
                            )),
                        toggle_row!("st-nixiso", "lock", "Nix daemon isolation", "Sandbox Nix builds and daemon access", nix_daemon_iso),
                        toggle_row!("st-gm", "media", "Feral GameMode", "Optimize performance while games run", gamemode),
                        toggle_row!("st-th", "cpu", "Intel Thermald", "Thermal management daemon", thermald),
                        toggle_row!("st-irq", "cpu", "IRQ balance", "Distribute interrupts across cores", irqbalance),
                        row(&t)
                            .child(row_icon("health", BadgeTone::Muted, &t))
                            .child(row_text("OOMD PSI limit", "Act when memory pressure reaches this level", &t))
                            .child(stepper(
                                "st-oomd",
                                self.settings.oomd_limit,
                                "%",
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.oomd_limit =
                                        (this.settings.oomd_limit - 5).max(50);
                                    cx.notify();
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.settings.oomd_limit =
                                        (this.settings.oomd_limit + 5).min(95);
                                    cx.notify();
                                }),
                            )),
                    ],
                );
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(
                        section_title(
                            "Network",
                            Some("DNS, privacy, time synchronization, and transport"),
                            None,
                            &t,
                        )
                        .child(dns_card),
                    )
                    .child(
                        section_title("Traffic shaping", Some("CAKE SQM and interactive QoS"), None, &t)
                            .child(shaping_card),
                    )
                    .child(
                        section_title(
                            "Performance",
                            Some("Tuning, scheduler, shader cache, and pressure handling"),
                            None,
                            &t,
                        )
                        .child(tuning_card),
                    )
                    .into_any_element()
            }
            4 => {
                // Performance shortcut tab: reuse same controls in focused form.
                let perf_card = rows_card(
                    &t,
                    vec![
                        toggle_row!("st-ptun", "activity", "Performance tuning", "Apply profile-aware kernel and scheduler defaults", perf_tuning),
                        row(&t)
                            .child(row_icon("sliders", BadgeTone::Muted, &t))
                            .child(row_text("sched_ext scheduler", "Scheduler used when performance tuning is active", &t))
                            .child(select_bar!(perf_sched, "st-sc", schedulers())),
                        row(&t)
                            .child(row_icon("store", BadgeTone::Muted, &t))
                            .child(row_text("Shader cache maximum", "Maximum disk space for compiled shaders", &t))
                            .child(stepper(
                                "st-shmax",
                                self.settings.shader_max,
                                "GiB",
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.shader_max = (this.settings.shader_max - 1).max(1);
                                    cx.notify();
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.settings.shader_max =
                                        (this.settings.shader_max + 1).min(64);
                                    cx.notify();
                                }),
                            )),
                        toggle_row!("st-nixiso", "lock", "Nix daemon isolation", "Sandbox Nix builds and daemon access", nix_daemon_iso),
                        toggle_row!("st-gm", "media", "Feral GameMode", "Optimize performance while games run", gamemode),
                        toggle_row!("st-th", "cpu", "Intel Thermald", "Thermal management daemon", thermald),
                        toggle_row!("st-irq", "cpu", "IRQ balance", "Distribute interrupts across cores", irqbalance),
                        row(&t)
                            .child(row_icon("health", BadgeTone::Muted, &t))
                            .child(row_text("OOMD PSI limit", "Act when memory pressure reaches this level", &t))
                            .child(stepper(
                                "st-oomd",
                                self.settings.oomd_limit,
                                "%",
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.oomd_limit =
                                        (this.settings.oomd_limit - 5).max(50);
                                    cx.notify();
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.settings.oomd_limit =
                                        (this.settings.oomd_limit + 5).min(95);
                                    cx.notify();
                                }),
                            )),
                    ],
                );
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(
                        section_title(
                            "Performance",
                            Some("Tuning, scheduler, shader cache, and pressure handling"),
                            None,
                            &t,
                        )
                        .child(perf_card),
                    )
                    .into_any_element()
            }
            5 => {
                // Raw manifest.
                let has_backup = self
                    .cached_shell
                    .as_ref()
                    .and_then(|s| s.diff.as_ref().ok())
                    .is_some_and(|d| d.has_backup);
                let raw_actions = div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        btn("st-raw-reload", "Reload", BtnVariant::Regular, false, &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.refresh_settings_state(cx);
                                this.set_status(true, "Reloaded manifest.json from disk.", cx);
                            }),
                        ),
                    )
                    .child(
                        btn(
                            "st-raw-fmt",
                            "Validate & format",
                            BtnVariant::Regular,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let raw = this.settings.raw_manifest.read(cx).text().to_string();
                            match JsonValue::parse(&raw) {
                                Ok(doc) => match validate_manifest(&doc) {
                                    Ok(()) => {
                                        this.settings.raw_manifest.update(cx, |i, cx| {
                                            i.set_text(format!("{}\n", doc.to_string_pretty()), cx)
                                        });
                                        this.set_status(
                                            true,
                                            "JSON syntax and Schema v2 contract verified.",
                                            cx,
                                        );
                                    }
                                    Err(errs) => this.set_status(
                                        false,
                                        format!("Schema v2 errors: {}", errs.join("; ")),
                                        cx,
                                    ),
                                },
                                Err(e) => this.set_status(false, e.to_string(), cx),
                            }
                        })),
                    )
                    .child(
                        btn(
                            "st-raw-save",
                            "Save atomically",
                            BtnVariant::Suggested,
                            false,
                            &t,
                        )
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
                        !has_backup,
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.open_confirm(
                                "Restore backup manifest",
                                "Overwrite manifest.json with manifest.json.bak?",
                                None,
                                "Restore .bak",
                                true,
                                ConfirmAction::RestoreManifestBackup,
                                cx,
                            );
                        }),
                    ));
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(section_title(
                        "manifest.json",
                        Some("Edit the declarative configuration directly. Validate before saving."),
                        Some(raw_actions.into_any_element()),
                        &t,
                    ))
                    .child(card(&t).child(self.settings.raw_manifest.clone()))
                    .into_any_element()
            }
            6 => {
                // Environment and simulation mode.
                let dry_run_row = row(&t)
                    .child(row_icon("activity", BadgeTone::Muted, &t))
                    .child(row_text(
                        "Simulation mode",
                        "Preview actions without modifying files or system state",
                        &t,
                    ))
                    .child(switch(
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
                    ));
                let env_rows: Vec<Div> = self
                    .cfg
                    .entries()
                    .into_iter()
                    .map(|e| {
                        row(&t)
                            .items_start()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .w_full()
                                    .min_w(px(0.0))
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(7.0))
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.fg)
                                            .child(e.key),
                                    )
                                    .child(
                                        div()
                                            .font_family("JetBrains Mono")
                                            .text_size(px(10.5))
                                            .text_color(t.fg_muted)
                                            .child(e.env_var),
                                    )
                                    .child(status_text(
                                        "info",
                                        e.origin.as_str(),
                                        BadgeTone::Muted,
                                        &t,
                                    )),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .min_w(px(0.0))
                                    .font_family("JetBrains Mono")
                                    .text_size(px(11.0))
                                    .text_color(t.fg_secondary)
                                    .child(e.value),
                            )
                    })
                    .collect();
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(
                        section_title(
                            "Runtime and paths",
                            Some("Precedence: session override > STRATA_* environment > auto-discovered default"),
                            None,
                            &t,
                        )
                        .child(rows_card(&t, vec![dry_run_row])),
                    )
                    .child(
                        section_title("Current environment", None, None, &t)
                            .child(rows_card(&t, env_rows)),
                    )
                    .into_any_element()
            }
            _ => {
                // Device, language, and profile.
                let device_card = rows_card(
                    &t,
                    vec![
                        pair_row(
                            field_box(
                                "Hostname",
                                self.settings.hostname.clone().into_any_element(),
                                &t,
                            ),
                            field_box(
                                "Primary username",
                                self.settings.username.clone().into_any_element(),
                                &t,
                            ),
                        )
                        .px(px(14.0))
                        .py(px(10.0)),
                        pair_row(
                            field_box(
                                "Time zone (IANA)",
                                self.settings.timezone.clone().into_any_element(),
                                &t,
                            ),
                            field_box(
                                "Locale",
                                self.settings.locale.clone().into_any_element(),
                                &t,
                            ),
                        )
                        .px(px(14.0))
                        .py(px(10.0)),
                        pair_row(
                            field_box(
                                "Keyboard layout",
                                self.settings.kb_layout.clone().into_any_element(),
                                &t,
                            ),
                            field_box(
                                "Keyboard variant",
                                self.settings.kb_variant.clone().into_any_element(),
                                &t,
                            ),
                        )
                        .px(px(14.0))
                        .py(px(10.0)),
                        single_field(
                            "Keyboard options",
                            self.settings.kb_options.clone().into_any_element(),
                            &t,
                        )
                        .px(px(14.0))
                        .py(px(10.0)),
                    ],
                );
                let profile_card = rows_card(
                    &t,
                    vec![
                        row(&t)
                            .items_start()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(row_text(
                                "Hardware profile",
                                "Default power, performance, and storage behavior",
                                &t,
                            ))
                            .child(select_bar!(profile, "st-pr", profiles())),
                        row(&t)
                            .items_start()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(row_text(
                                "Design palette",
                                "Accent used by the Control Center and supported desktop apps",
                                &t,
                            ))
                            .child(select_bar!(palette, "st-pa", palettes())),
                    ],
                );
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(
                        section_title(
                            "Device and language",
                            Some("Identity, time, locale, and keyboard"),
                            None,
                            &t,
                        )
                        .child(device_card),
                    )
                    .child(
                        section_title(
                            "Profile and appearance",
                            Some("Advanced overrides for the active computer"),
                            None,
                            &t,
                        )
                        .child(profile_card),
                    )
                    .into_any_element()
            }
        };

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(tab_bar)
            .child(toolbar)
            .child(body)
            .into_any_element()
    }
}
