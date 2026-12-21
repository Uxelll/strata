//! StrataOS Native GPUI Desktop Control Center & System Installer.
//!
//! Presentation layer built strictly on `gpui 0.2.2` while keeping all OS, NixOS,
//! storage, package, and installer logic inside `strata-core` and
//! domain service modules. Modularized across `shell`, `modals`, `workers`, `actions`,
//! `state`, `design_system`, `text_input`, and workspace `page_*` views.

mod actions;
mod appstream;
mod assets;
mod build_log;
mod design_system;
mod modals;
mod page_diagnostics;
mod page_installer;
mod page_lifecycle;
mod page_overview;
mod page_packages;
mod page_persistence;
mod page_profiles;
mod page_security;
mod page_settings;
mod page_snapshots;
mod page_themes;
mod shell;
mod software;
mod state;
mod tack;
mod text_input;
mod workers;
mod workspace;

use crate::config::AppConfig;
use crate::lifecycle::{get_manifest_diff, get_system_status_with_doc};
use crate::packages::compute_package_sync_for_config;
use crate::state::{
    default_manifest_template, load_manifest, load_or_default_manifest, origin_manifest_template,
};
use crate::theme::{current_theme_id, get_theme, tokens_for_theme, DesignTokens};

use design_system::{icon, notice, BadgeTone};
use gpui::{
    actions, div, prelude::*, px, size, AnyElement, App, Application, Bounds, Context, Entity,
    FocusHandle, Focusable, KeyBinding, Window, WindowBounds, WindowOptions,
};
use state::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;
use text_input::{bind_text_input_keys, TextInput, TextInputEvent};

actions!(
    strata_app,
    [
        OpenCommandPalette,
        ToggleConsole,
        RefreshActive,
        CloseOverlay,
        QuitApp,
    ]
);

pub struct StrataApp {
    pub cfg: AppConfig,
    pub tokens: DesignTokens,
    pub active_theme_id: String,
    pub active_page: String,
    pub installer_mode: bool,
    pub sidebar_open: bool,
    pub menu_open: bool,
    pub tasks_open: bool,
    pub cart_open: bool,
    pub task_query: Entity<TextInput>,
    pub completion_summary: Option<workspace::CompletionSummary>,
    expanded_sections: HashSet<&'static str>,
    pub console_visible: bool,
    build_log: build_log::BuildLog,
    pub console_expanded: bool,
    pub console_lines: VecDeque<String>,
    pub worker_busy: bool,
    pub worker_title: String,
    pub worker_progress: Option<f32>,
    pub worker_detail: String,
    pub status_banner: Option<(bool, String)>,
    pub toast: Option<String>,
    toast_seq: u64,
    pub cached_shell: Option<ShellSnapshot>,
    pub dirty_pages: HashSet<String>,
    pub active_modal: Option<ModalState>,
    pub focus_handle: FocusHandle,

    pub lifecycle: LifecycleState,
    pub diag: DiagnosticsState,
    pub packages: PackagesState,
    pub persist: PersistenceState,
    pub profiles: ProfilesState,
    pub security: SecurityState,
    pub snapshots: SnapshotsState,
    pub settings: SettingsState,
    pub installer: InstallerState,
}

impl Focusable for StrataApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn run_app(
    cfg: AppConfig,
    initial_page: String,
    installer_mode: bool,
    auto_close_ms: Option<u32>,
) -> i32 {
    Application::new()
        .with_assets(assets::StrataAssets)
        .run(move |cx: &mut App| {
        cx.bind_keys([
            KeyBinding::new("ctrl-k", OpenCommandPalette, None),
            KeyBinding::new("ctrl-j", ToggleConsole, None),
            KeyBinding::new("ctrl-r", RefreshActive, None),
            KeyBinding::new("escape", CloseOverlay, None),
            KeyBinding::new("ctrl-q", QuitApp, None),
        ]);
        bind_text_input_keys(cx);

        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let title = if installer_mode {
            "Install StrataOS".to_string()
        } else {
            "StrataOS Control Center".to_string()
        };
        let preferred = size(px(1200.0), px(760.0));
        // Wayland may deliver output dimensions only after the first window opens.
        let display = cx.primary_display().or_else(|| cx.displays().into_iter().next());
        let bounds = match display.filter(|d| {
            let screen = d.bounds().size;
            screen.width > px(0.0) && screen.height > px(0.0)
        }) {
            Some(display) => {
                let screen = display.bounds().size;
                let initial = size(
                    preferred.width.min(screen.width * 0.96),
                    preferred.height.min(screen.height * 0.88),
                );
                WindowBounds::Windowed(Bounds::centered(Some(display.id()), initial, cx))
            }
            _ => WindowBounds::Maximized(Bounds::centered(None, preferred, cx)),
        };

        let win = cx.open_window(
            WindowOptions {
                window_bounds: Some(bounds),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(title.into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                focus: true,
                show: true,
                is_resizable: true,
                is_movable: true,
                is_minimizable: true,
                ..Default::default()
            },
            move |window, cx| {
                cx.new(|cx| {
                    let app = StrataApp::new(cfg, initial_page, installer_mode, cx);
                    // Keep shortcuts reachable at startup and after a modal input disappears.
                    window.focus(&app.focus_handle);
                    cx.on_focus_lost(window, |app, window, _| window.focus(&app.focus_handle))
                        .detach();
                    app
                })
            },
        );
        if win.is_err() {
            eprintln!("failed to open GPUI window");
            cx.quit();
            return;
        }
        cx.activate(true);

        if let Some(ms) = auto_close_ms {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(ms as u64))
                    .await;
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        }
    });
    0
}

impl StrataApp {
    fn new(
        cfg: AppConfig,
        initial_page: String,
        installer_mode: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let active_theme_id = current_theme_id(&cfg);
        let tokens = tokens_for_theme(get_theme(&active_theme_id));
        let t = tokens;

        let mk_input = |ph: &str, val: &str, cx: &mut Context<Self>| {
            let ent =
                cx.new(|cx| TextInput::new_with_value(cx, ph.to_string(), val.to_string(), t));
            cx.subscribe(&ent, |_, _, _: &TextInputEvent, cx| cx.notify())
                .detach();
            ent
        };
        let mk_pw = |ph: &str, cx: &mut Context<Self>| {
            let ent = cx.new(|cx| TextInput::new_password(cx, ph.to_string(), t));
            cx.subscribe(&ent, |_, _, _: &TextInputEvent, cx| cx.notify())
                .detach();
            ent
        };
        let mk_multi = |ph: &str, h: f32, cx: &mut Context<Self>| {
            let ent = cx.new(|cx| TextInput::new_multiline(cx, ph.to_string(), h, t));
            cx.subscribe(&ent, |_, _, _: &TextInputEvent, cx| cx.notify())
                .detach();
            ent
        };

        let default_edition = match std::env::var("STRATA_EDITION").ok().as_deref() {
            Some("standard") => "standard".to_string(),
            _ => "origin".to_string(),
        };
        let is_origin_installer = default_edition == "origin";

        let mut app = Self {
            cfg,
            tokens,
            active_theme_id,
            active_page: initial_page.clone(),
            installer_mode,
            sidebar_open: false,
            menu_open: false,
            tasks_open: false,
            cart_open: false,
            task_query: mk_input("Describe a task or search features…", "", cx),
            completion_summary: None,
            expanded_sections: HashSet::new(),
            console_visible: false,
            build_log: Default::default(),
            console_expanded: false,
            console_lines: VecDeque::new(),
            worker_busy: false,
            worker_title: "Idle".into(),
            worker_progress: None,
            worker_detail: "Ready".into(),
            status_banner: None,
            toast: None,
            toast_seq: 0,
            cached_shell: None,
            dirty_pages: HashSet::new(),
            active_modal: None,
            focus_handle: cx.focus_handle(),
            lifecycle: LifecycleState {
                boot_only: false,
                clean_mode: 0,
                clean_keep: 5,
                clean_since: mk_input("Duration (e.g. 14d)", "14d", cx),
                clean_optimise: false,
                nix_mount: None,
                generations: Vec::new(),
            },
            diag: DiagnosticsState::default(),
            packages: PackagesState {
                inventory: Default::default(),
                tab: 0,
                add_input: {
                    let ent = mk_input(
                        "Package names, e.g. tmux, htop, kdePackages.okular",
                        "",
                        cx,
                    );
                    cx.subscribe(&ent, |this, _, ev: &TextInputEvent, cx| {
                        if matches!(ev, TextInputEvent::Submit(_)) {
                            this.action_add_declared_packages(cx);
                        }
                    })
                    .detach();
                    ent
                },
                nix_search_input: {
                    let ent = mk_input("Search nixpkgs packages…", "", cx);
                    cx.subscribe(&ent, |this, _, ev: &TextInputEvent, cx| {
                        if matches!(ev, TextInputEvent::Submit(_)) {
                            this.trigger_async_package_search(cx);
                        }
                    })
                    .detach();
                    ent
                },
                filter_input: mk_input("Filter declared packages...", "", cx),
                flatpak_input: mk_input("Flathub app ID, e.g. com.discordapp.Discord", "", cx),
                tack_filter: {
                    let input = mk_input("Package or repository", "", cx);
                    cx.subscribe(&input, |this, _, _: &TextInputEvent, _| {
                        this.packages.tack.page = 0;
                    })
                    .detach();
                    input
                },
                tack: Default::default(),
                sort_asc: true,
                selected: HashSet::new(),
                verify_cache: HashMap::new(),
                nixpkgs_pill: "nixpkgs: locked".into(),
                verify_seq: 0,
                verify_loading: false,
                search_seq: 0,
                search_loading: false,
                detail: None,
                detail_seq: 0,
                installing: None,
                last_search_query: String::new(),
                last_search_hits: Vec::new(),
                last_search_error: None,
                devenv_scan: Default::default(),
                devenv_filter: mk_input("Filter projects or languages", "", cx),
                devenv_loading: false,
                saving_project_tools: false,
                devenv_scan_seq: 0,
            },
            persist: PersistenceState {
                preset: "workstation".into(),
                scope_system: false,
                kind_file: false,
                path_input: mk_input("Path, e.g. Workspace or .config/app", "", cx),
                search_input: mk_input("Filter persistence rules…", "", cx),
                show_builtins: false,
                mounted_paths: HashSet::new(),
                builtin_ledger: None,
            },
            profiles: ProfilesState {
                feature_search: mk_input("Search features…", "", cx),
                feature_filter: "all".into(),
                has_battery: false,
                has_kvm: false,
            },
            security: SecurityState {
                hardening: "standard".into(),
                firewall: true,
                tcp_ports: mk_input("e.g. 8080, 8000-8010", "", cx),
                udp_ports: mk_input("e.g. 51820, 60000-60010", "", cx),
                apparmor: false,
                usbguard: false,
                fido2: false,
                auditd: false,
                ssh_enable: false,
                ssh_port: 22,
                pw_auth: true,
                new_key: mk_input("Public key (ssh-ed25519 or ssh-rsa)", "", cx),
                extra_user: mk_input("Username (e.g. ops)", "", cx),
                extra_wheel: false,
                pw_user: mk_input("Username", "user", cx),
                pw1: mk_pw("New login password", cx),
                pw2: mk_pw("Confirm new password", cx),
            },
            snapshots: SnapshotsState {
                label: mk_input("Snapshot label (e.g. manual, pre-upgrade)", "manual", cx),
                keep_count: 10,
                rec_enable: true,
                rec_schedule: "daily".into(),
                rec_retention: 14,
                rec_min_free: 10,
                rec_pre_rebuild: true,
                rec_boot_health: true,
                restore_snap: mk_input("Select a snapshot first", "", cx),
                restore_path: mk_input("Relative path (e.g. homes/user/.config)", "", cx),
                list: Vec::new(),
                persist_mount: None,
            },
            settings: SettingsState {
                active_tab: 0,
                show_storage_sec: false,
                show_gpu_sec: false,
                show_net_sec: false,
                hostname: mk_input("strata", "", cx),
                username: mk_input("user", "", cx),
                timezone: mk_input("UTC", "", cx),
                locale: mk_input("en_US.UTF-8", "", cx),
                kb_layout: mk_input("us", "", cx),
                kb_variant: mk_input("", "", cx),
                kb_options: mk_input("", "", cx),
                profile: "desktop".into(),
                palette: "obsidian-cyan".into(),
                disk: mk_input("/dev/nvme0n1", "", cx),
                encryption: false,
                smartd: false,
                tpm2_unlock: false,
                tmpfs_root: mk_input("25%", "", cx),
                tmpfs_tmp: mk_input("25%", "", cx),
                zram_pct: 100,
                zram_max: 8,
                btrfs_auto_balance: true,
                kernel: "latest".into(),
                virt: "none".into(),
                fwupd: true,
                thunderbolt: false,
                sensors: false,
                battery_limit: 0,
                nvidia_open: true,
                gpu_intel: false,
                gpu_amd: false,
                gpu_nvidia: false,
                prime_intel: mk_input("PCI:0:2:0 (optional)", "", cx),
                prime_amd: mk_input("PCI:5:0:0 (optional)", "", cx),
                prime_nvidia: mk_input("PCI:1:0:0 (optional)", "", cx),
                dns: "system".into(),
                dns_dot: "opportunistic".into(),
                dnssec: "allow-downgrade".into(),
                mdns: false,
                mac_rand: false,
                tailscale: false,
                nts: false,
                tcp_bbr: true,
                mtu_probe: true,
                sqm_en: false,
                sqm_up: 50,
                sqm_down: 0,
                sqm_rtt: mk_input("50ms", "50ms", cx),
                qos_en: true,
                qos_dscp: "ef".into(),
                qos_prio: 6,
                qos_ports: mk_input("27015-27050, 3478, 4379-4380", "", cx),
                perf_tuning: true,
                perf_sched: "auto".into(),
                shader_max: 4,
                nix_daemon_iso: true,
                gamemode: false,
                thermald: false,
                irqbalance: false,
                oomd_limit: 80,
                raw_manifest: mk_multi("{}\n", 360.0, cx),
            },
            installer: InstallerState {
                edition: default_edition,
                current_step: 0,
                loading: false,
                preflight: None,
                job_active: false,
                job_started: None,
                job_elapsed_secs: None,
                job_ok: None,
                job_percent: 0,
                job_phase: "Ready to install".into(),
                job_detail: "Complete steps 1–5 to install StrataOS Origin.".into(),
                job_summary: String::new(),
                job_log_lines: Vec::new(),
                show_tech_log: false,
                show_advanced_target: false,
                disk: mk_input("/dev/nvme0n1", "/dev/vda", cx),
                target_root: mk_input("/mnt (live) or staging path", "/mnt", cx),
                encryption: true,
                use_login_pw_luks: true,
                luks_pw1: mk_pw("Dedicated LUKS passphrase", cx),
                luks_pw2: mk_pw("Confirm LUKS passphrase", cx),
                hostname: mk_input(
                    "strata-origin",
                    if is_origin_installer {
                        "strata-origin"
                    } else {
                        "strata"
                    },
                    cx,
                ),
                username: mk_input("user", "user", cx),
                pw1: mk_pw("Login password", cx),
                pw2: mk_pw("Confirm login password", cx),
                pw_hash_cache: String::new(),
                locale: mk_input("en_US.UTF-8", "en_US.UTF-8", cx),
                keyboard: mk_input("us", "us", cx),
                timezone: mk_input("UTC or Europe/Berlin", "UTC", cx),
                dns: "system".into(),
                network: crate::json::JsonValue::Object(Vec::new()),
                profile: "desktop".into(),
                desktop_environment: "plasma".into(),
                palette: if is_origin_installer {
                    "origin-stone"
                } else {
                    "obsidian-cyan"
                }
                .into(),
                gpus_cache: Vec::new(),
                prime_cache: None,
                preseed_imported: false,
                selected_disk: None,
                mounts_cache: String::new(),
            },
        };

        app.mark_all_dirty();
        app.refresh_shell_snapshot(cx);
        app.refresh_page_state(&initial_page, false, cx);
        app
    }

    pub fn update_tokens(&mut self, palette_id: &str, cx: &mut Context<Self>) {
        self.active_theme_id = palette_id.to_string();
        let t = tokens_for_theme(get_theme(palette_id));
        self.tokens = t;

        let inputs = [
            &self.lifecycle.clean_since,
            &self.task_query,
            &self.packages.add_input,
            &self.packages.nix_search_input,
            &self.packages.filter_input,
            &self.packages.flatpak_input,
            &self.packages.tack_filter,
            &self.packages.devenv_filter,
            &self.persist.path_input,
            &self.persist.search_input,
            &self.profiles.feature_search,
            &self.security.tcp_ports,
            &self.security.udp_ports,
            &self.security.new_key,
            &self.security.extra_user,
            &self.security.pw_user,
            &self.security.pw1,
            &self.security.pw2,
            &self.snapshots.label,
            &self.snapshots.restore_snap,
            &self.snapshots.restore_path,
            &self.settings.hostname,
            &self.settings.username,
            &self.settings.timezone,
            &self.settings.locale,
            &self.settings.kb_layout,
            &self.settings.kb_variant,
            &self.settings.kb_options,
            &self.settings.disk,
            &self.settings.tmpfs_root,
            &self.settings.tmpfs_tmp,
            &self.settings.prime_intel,
            &self.settings.prime_amd,
            &self.settings.prime_nvidia,
            &self.settings.sqm_rtt,
            &self.settings.qos_ports,
            &self.settings.raw_manifest,
            &self.installer.disk,
            &self.installer.target_root,
            &self.installer.luks_pw1,
            &self.installer.luks_pw2,
            &self.installer.hostname,
            &self.installer.username,
            &self.installer.pw1,
            &self.installer.pw2,
            &self.installer.locale,
            &self.installer.keyboard,
            &self.installer.timezone,
        ];
        for ent in inputs {
            ent.update(cx, |inp, cx| inp.set_tokens(t, cx));
        }
        match &self.active_modal {
            Some(ModalState::CommandPalette { query }) => {
                query.update(cx, |inp, cx| inp.set_tokens(t, cx));
            }
            Some(ModalState::PathPrompt { input, .. }) => {
                input.update(cx, |inp, cx| inp.set_tokens(t, cx));
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn mark_all_dirty(&mut self) {
        for item in NAV_ITEMS {
            self.dirty_pages.insert(item.id.to_string());
        }
    }

    pub fn refresh_shell_snapshot(&mut self, cx: &mut Context<Self>) {
        let doc_res = load_manifest(&self.cfg.manifest_path.value);
        let manifest_exists = doc_res.is_ok() || self.cfg.manifest_path.value.exists();
        let status = get_system_status_with_doc(
            &self.cfg,
            manifest_exists,
            doc_res.as_ref().map_err(|e| e.as_str()),
        );
        let doc = doc_res.unwrap_or_else(|_| {
            if std::env::var("STRATA_EDITION").as_deref() == Ok("standard") {
                default_manifest_template()
            } else {
                origin_manifest_template()
            }
        });
        let diff = get_manifest_diff(&self.cfg);
        let pkg_sync = compute_package_sync_for_config(&self.cfg, &doc);
        self.cached_shell = Some(ShellSnapshot {
            status,
            diff,
            doc,
            pkg_sync,
        });
        cx.notify();
    }

    pub fn cached_doc(&self) -> crate::json::JsonValue {
        self.cached_shell
            .as_ref()
            .map(|s| s.doc.clone())
            .unwrap_or_else(|| load_or_default_manifest(&self.cfg))
    }

    pub fn switch_to_page(&mut self, page_id: &str, cx: &mut Context<Self>) {
        if self.installer_mode {
            return;
        }
        let canonical = state::canonical_page_id(page_id);
        let target = if NAV_ITEMS.iter().any(|n| n.id == canonical) {
            canonical.to_string()
        } else {
            "overview".to_string()
        };
        if target == "packages" {
            self.packages.detail = None;
        }
        if target == "overview" {
            self.completion_summary = None;
        }
        self.active_page = target.clone();
        self.sidebar_open = false;
        self.menu_open = false;
        self.tasks_open = false;
        self.cart_open = false;
        self.task_query.update(cx, |input, cx| input.clear(cx));
        self.refresh_page_if_dirty(&target, cx);
        cx.notify();
    }

    pub fn refresh_page_if_dirty(&mut self, page_id: &str, cx: &mut Context<Self>) {
        if self.dirty_pages.remove(page_id) {
            self.refresh_page_state(page_id, true, cx);
        }
    }

    pub fn refresh_page_state(&mut self, page_id: &str, force_async: bool, cx: &mut Context<Self>) {
        match page_id {
            "lifecycle" => self.refresh_lifecycle_state(cx),
            "diagnostics" => {
                if (force_async || self.diag.report.is_none()) && !self.diag.loading {
                    self.trigger_async_diagnostics(false, false, false, None, cx);
                }
            }
            "packages" => {
                self.refresh_packages_state();
                if self.packages.tab == 2 {
                    self.load_tack(cx);
                }
            }
            "persistence" => self.refresh_persistence_state(cx),
            "profiles" => self.refresh_profiles_state(cx),
            "security" => self.refresh_security_state(cx),
            "snapshots" => self.refresh_snapshots_state(cx),
            "settings" => self.refresh_settings_state(cx),
            "installer"
                if (force_async || self.installer.preflight.is_none())
                    && !self.installer.loading
                    && !self.installer.job_active =>
            {
                self.trigger_async_preflight(None, cx);
            }
            _ => {}
        }
    }

    pub fn set_status(&mut self, ok: bool, msg: impl Into<String>, cx: &mut Context<Self>) {
        let m = msg.into();
        self.append_console_line(&format!(
            "[{}] {}",
            if ok { "OK" } else { "ERROR" },
            m.replace('\n', " ")
        ));
        if ok {
            self.status_banner = None;
            self.toast = Some(m);
            self.toast_seq = self.toast_seq.wrapping_add(1);
            let seq = self.toast_seq;
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs(4))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    if app.toast_seq == seq {
                        app.toast = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        } else {
            self.toast = None;
            self.status_banner = Some((false, m));
        }
        cx.notify();
    }

    pub fn append_console_line(&mut self, line: &str) {
        for part in line.lines() {
            if self.console_lines.len() >= 600 {
                self.console_lines.pop_front();
            }
            self.console_lines.push_back(part.to_string());
        }
    }

    fn details(
        &self,
        id: &'static str,
        label: &'static str,
        content: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.expanded_sections.contains(id);
        let t = self.tokens;
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .rounded(px(12.0))
            .bg(t.card_bg)
            .border_1()
            .border_color(t.border)
            .overflow_hidden()
            .child(
                div()
                    .id(id)
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .px(px(14.0))
                    .py(px(12.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded_sections.remove(id) {
                            this.expanded_sections.insert(id);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(t.fg)
                            .child(label),
                    )
                    .child(icon(
                        if open { "chevron-down" } else { "chevron-right" },
                        15.0,
                        t.fg_muted,
                    )),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .border_t_1()
                        .border_color(t.border)
                        .p(px(12.0))
                        .child(content),
                )
            })
            .into_any_element()
    }

    fn render_active_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.active_page.as_str() {
            "overview" => self.render_page_overview(window, cx),
            "lifecycle" => self.render_page_lifecycle(window, cx),
            "diagnostics" => self.render_page_diagnostics(window, cx),
            "packages" => self.render_page_packages(window, cx),
            "persistence" => self.render_page_persistence(window, cx),
            "profiles" => self.render_page_profiles(window, cx),
            "themes" => self.render_page_themes(window, cx),
            "security" => self.render_page_security(window, cx),
            "snapshots" => self.render_page_snapshots(window, cx),
            "settings" => self.render_page_settings(window, cx),
            "installer" => self.render_page_installer(window, cx),
            _ => self.render_page_overview(window, cx),
        }
    }
}

impl StrataApp {
    fn close_overlays(&mut self, cx: &mut Context<Self>) {
        if self.active_modal.is_some() {
            self.close_active_modal(cx);
            return;
        }
        if self.menu_open || self.sidebar_open {
            self.menu_open = false;
            self.sidebar_open = false;
            cx.notify();
            return;
        }
        if self.console_visible {
            self.console_visible = false;
            cx.notify();
            return;
        }
        if self.tasks_open {
            self.tasks_open = false;
            self.task_query.update(cx, |i, cx| i.clear(cx));
            cx.notify();
            return;
        }
        if self.cart_open {
            self.cart_open = false;
            cx.notify();
            return;
        }
        if !self.installer_mode && self.active_page != "overview" {
            self.switch_to_page("overview", cx);
            return;
        }
        if !self.installer_mode && self.completion_summary.is_some() {
            self.completion_summary = None;
        }
        cx.notify();
    }

    fn render_installer_root(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let compact = window.viewport_size().width < px(920.0);
        let header = self.render_headerbar(compact, cx);
        let page_body = self.render_active_page(window, cx);
        let error_banner = self.status_banner.as_ref().filter(|(ok, _)| !*ok).map(|(_, msg)| {
            notice(
                BadgeTone::Err,
                "Something didn't work",
                msg.clone(),
                Some(
                    div()
                        .id("dismiss-error")
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .size(px(26.0))
                        .rounded(px(999.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.status_banner = None;
                            cx.notify();
                        }))
                        .child(icon("x", 14.0, t.fg_muted))
                        .into_any_element(),
                ),
                &t,
            )
        });
        let scroll_id = format!("installer-step-{}", self.installer.current_step);
        let page_content = div()
            .w_full()
            .max_w(px(728.0))
            .mx_auto()
            .px(px(if compact { 20.0 } else { 32.0 }))
            .py(px(if compact { 18.0 } else { 26.0 }))
            .flex()
            .flex_col()
            .gap(px(18.0))
            .when_some(error_banner, |d, banner| d.child(banner))
            .child(page_body);
        div()
            .flex_1()
            .min_w(px(0.0))
            .min_h_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(t.window_bg)
            .child(header)
            .child(
                div()
                    .id(gpui::SharedString::from(scroll_id))
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(page_content),
            )
            .into_any_element()
    }
}

impl Render for StrataApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens;
        let mut root = div()
            .id("strata-root")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &OpenCommandPalette, window, cx| {
                this.open_command_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleConsole, _, cx| {
                this.toggle_console(cx);
            }))
            .on_action(cx.listener(|this, _: &RefreshActive, _, cx| {
                this.mark_all_dirty();
                this.refresh_shell_snapshot(cx);
                let p = this.active_page.clone();
                this.refresh_page_state(&p, true, cx);
                this.set_status(true, "Page refreshed.", cx);
            }))
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| {
                this.close_overlays(cx);
            }))
            .on_action(cx.listener(|_, _: &QuitApp, _, cx| {
                cx.quit();
            }))
            .relative()
            .size_full()
            .bg(t.window_bg)
            .text_color(t.fg)
            .font_family("Inter")
            .flex()
            .flex_row()
            .overflow_hidden();

        if self.installer_mode {
            root = root.child(self.render_installer_root(window, cx));
        } else {
            let compact = window.viewport_size().width < px(1000.0);
            let topbar = self.render_workspace_topbar(compact, cx);
            let page = self.render_workspace_page(window, cx);
            let content = div()
                .flex_1()
                .min_h_0()
                .flex()
                .when(!compact, |d| d.child(self.render_navigation(cx)))
                .child(page);
            root = root.child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .bg(t.window_bg)
                    .child(topbar)
                    .child(content),
            );

            if compact && self.sidebar_open {
                root = root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(
                            div()
                                .id("dismiss-navigation")
                                .absolute()
                                .inset_0()
                                .bg(gpui::black().opacity(0.35))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.sidebar_open = false;
                                    cx.notify();
                                })),
                        )
                        .child(self.render_navigation(cx)),
                );
            }
            if self.tasks_open {
                root = root.child(self.render_task_catalog_overlay(cx));
            } else if self.cart_open {
                root = root.child(self.render_cart_overlay(cx));
            }

            if self.menu_open && !self.tasks_open && !self.cart_open {
                let menu = self.render_menu(cx);
                root = root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(
                            div()
                                .id("menu-backdrop")
                                .absolute()
                                .inset_0()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.menu_open = false;
                                    cx.notify();
                                })),
                        )
                        .child(menu),
                );
            }
        }

        root = root.children(self.render_modal_overlay(cx));

        if let Some(msg) = self.toast.clone() {
            let success = t.success;
            let border = t.border;
            let popover = t.popover_bg;
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_end()
                    .justify_center()
                    .pb(px(22.0))
                    .child(
                        div()
                            .id("strata-toast")
                            .max_w(px(520.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(9.0))
                            .px(px(15.0))
                            .py(px(10.0))
                            .rounded(px(999.0))
                            .bg(popover)
                            .border_1()
                            .border_color(border)
                            .shadow_lg()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toast = None;
                                cx.notify();
                            }))
                            .child(icon("check-circle", 16.0, success))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(t.fg)
                                    .child(msg),
                            ),
                    ),
            );
        }

        root
    }
}
