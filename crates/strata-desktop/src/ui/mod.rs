//! StrataOS Native GPUI Desktop Control Center & System Installer.
//!
//! Presentation layer built strictly on `gpui 0.2.2` while keeping all OS, NixOS,
//! storage, package, Nix profile, and installer logic inside `strata-core` and
//! domain service modules. Modularized across `shell`, `modals`, `workers`, `actions`,
//! `state`, `design_system`, `text_input`, and 13 focused workspace `page_*` views.

mod actions;
mod design_system;
mod modals;
mod page_diagnostics;
mod page_display;
mod page_installer;
mod page_intelligence;
mod page_lifecycle;
mod page_nix_profiles;
mod page_overview;
mod page_packages;
mod page_persistence;
mod page_profiles;
mod page_security;
mod page_settings;
mod page_snapshots;
mod page_themes;
mod shell;
mod state;
mod text_input;
mod workers;

use crate::config::AppConfig;
use crate::lifecycle::{get_manifest_diff, get_system_status};
use crate::packages::compute_package_sync_for_config;
use crate::state::load_or_default_manifest;
use crate::theme::{current_theme_id, get_theme, tokens_for_theme, DesignTokens};
use crate::VERSION;

use design_system::{badge, BadgeTone};
use gpui::{
    actions, div, prelude::*, px, size, AnyElement, App, Application, Bounds, Context, FocusHandle,
    Focusable, KeyBinding, Window, WindowBounds, WindowOptions,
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
    pub focused_mode: bool,
    pub sidebar_visible: bool,
    pub console_visible: bool,
    pub console_expanded: bool,
    pub console_lines: VecDeque<String>,
    pub worker_busy: bool,
    pub worker_title: String,
    pub worker_progress: Option<f32>,
    pub worker_detail: String,
    pub status_banner: Option<(bool, String)>,
    pub cached_shell: Option<ShellSnapshot>,
    pub dirty_pages: HashSet<String>,
    pub active_modal: Option<ModalState>,
    pub focus_handle: FocusHandle,

    pub overview: OverviewState,
    pub lifecycle: LifecycleState,
    pub diag: DiagnosticsState,
    pub intelligence: IntelligenceState,
    pub packages: PackagesState,
    pub nix_profiles: NixProfilesState,
    pub persist: PersistenceState,
    pub profiles: ProfilesState,
    pub display: DisplayState,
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
    Application::new().run(move |cx: &mut App| {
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
            "StrataOS Origin — System Installer".to_string()
        } else {
            format!("StrataOS Origin ({})", VERSION)
        };
        let bounds = Bounds::centered(None, size(px(1280.0), px(820.0)), cx);

        let win = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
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
            move |_window, cx| cx.new(|cx| StrataApp::new(cfg, initial_page, installer_mode, cx)),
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
            focused_mode: true,
            sidebar_visible: !installer_mode,
            console_visible: false,
            console_expanded: false,
            console_lines: VecDeque::new(),
            worker_busy: false,
            worker_title: "Idle".into(),
            worker_progress: None,
            worker_detail: "Ready".into(),
            status_banner: None,
            cached_shell: None,
            dirty_pages: HashSet::new(),
            active_modal: None,
            focus_handle: cx.focus_handle(),
            overview: OverviewState::default(),
            lifecycle: LifecycleState {
                boot_only: false,
                commit_flake: false,
                rebuild_after_flake: false,
                clean_mode: 0,
                clean_keep: 5,
                clean_since: mk_input("Duration (e.g. 14d)", "14d", cx),
                clean_optimise: false,
                flake_inputs: Vec::new(),
                nix_mount: None,
                generations: Vec::new(),
            },
            diag: DiagnosticsState::default(),
            intelligence: IntelligenceState::default(),
            packages: PackagesState {
                add_input: {
                    let ent = mk_input(
                        "Declare attributes (e.g. tmux, htop, jq, kdePackages.okular)",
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
                    let ent = mk_input(
                        "Search nixpkgs attribute names (e.g. okular, postgres, nerd-fonts.fira)...",
                        "",
                        cx,
                    );
                    cx.subscribe(&ent, |this, _, ev: &TextInputEvent, cx| {
                        if matches!(ev, TextInputEvent::Submit(_)) {
                            this.trigger_async_package_search(cx);
                        }
                    })
                    .detach();
                    ent
                },
                filter_input: mk_input("Filter declared packages...", "", cx),
                active_category: "cli".into(),
                status_filter: "all".into(),
                sort_asc: true,
                selected: HashSet::new(),
                verify_cache: HashMap::new(),
                profile_pkgs_cache: Vec::new(),
                profile_scan_seq: 0,
                nixpkgs_pill: "nixpkgs: locked".into(),
                active_profile_name: String::new(),
                active_profile_path: None,
                verify_seq: 0,
                verify_loading: false,
                search_seq: 0,
                search_loading: false,
                last_search_query: String::new(),
                last_search_hits: Vec::new(),
                last_search_error: None,
                show_profile_crossref: false,
                show_builtins: false,
                show_history: false,
            },
            nix_profiles: NixProfilesState {
                custom_path: {
                    let ent = mk_input(
                        "Open or create profile path (e.g. dev or ~/.local/state/nix/profiles/dev)",
                        "",
                        cx,
                    );
                    cx.subscribe(&ent, |this, _, ev: &TextInputEvent, cx| {
                        if matches!(ev, TextInputEvent::Submit(_)) {
                            this.action_open_custom_nix_profile(cx);
                        }
                    })
                    .detach();
                    ent
                },
                pkg_add: {
                    let ent = mk_input(
                        "Package or flake installable (e.g. ripgrep, nixpkgs#jq, github:owner/repo#pkg)",
                        "",
                        cx,
                    );
                    cx.subscribe(&ent, |this, _, ev: &TextInputEvent, cx| {
                        if matches!(ev, TextInputEvent::Submit(_)) {
                            this.action_add_profile_package(cx);
                        }
                    })
                    .detach();
                    ent
                },
                pkg_filter: mk_input("Filter installed packages...", "", cx),
                wipe_older: mk_input("e.g. 14d (blank = all non-current)", "", cx),
                selected_profile_path: None,
                active_tab: 0,
                compare_from_gen: None,
                compare_to_gen: None,
                snapshot: None,
                loading: false,
                show_history: false,
            },
            persist: PersistenceState {
                preset: "workstation".into(),
                scope_system: false,
                kind_file: false,
                path_input: mk_input("e.g. Workspace or .config/app (or /srv/data)", "", cx),
                search_input: mk_input("Filter custom & built-in rules...", "", cx),
                show_builtins: false,
                mounted_paths: HashSet::new(),
                builtin_ledger: None,
            },
            profiles: ProfilesState {
                compare_target: None,
                feature_search: mk_input("Search features, packages, or services...", "", cx),
                feature_filter: "all".into(),
                perf_tuning: true,
                perf_scheduler: "auto".into(),
                perf_shader_gib: 4,
                perf_nix_iso: true,
                perf_gamemode: false,
                perf_thermald: false,
                perf_irq: false,
                perf_oomd_pct: 80,
                show_history: false,
                has_battery: false,
                has_kvm: false,
            },
            display: DisplayState {
                motion_profile: "standard".into(),
                audio_profile: "balanced".into(),
                kde_connect: false,
                night_light_enable: false,
                night_light_temp: 3500,
                out_input: mk_input("DP-1, HDMI-A-1, eDP-1", "", cx),
                mode_input: mk_input("2560x1440@165 or preferred", "preferred", cx),
                pos_input: mk_input("0,0 or auto", "auto", cx),
                scale_input: mk_input("1, 1.25, 1.5", "1", cx),
                vrr: "automatic".into(),
                rotation: "normal".into(),
                detected_outputs: Vec::new(),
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
                new_key: mk_input("ssh-ed25519 AAAA... user@host", "", cx),
                extra_user: mk_input("Username (lowercase, e.g. ops)", "", cx),
                extra_wheel: false,
                pw_user: mk_input("Username (defaults to primary user)", "user", cx),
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
                restore_snap: mk_input("Select snapshot on the left", "", cx),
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
                dns: if is_origin_installer {
                    "quad9"
                } else {
                    "system"
                }
                .into(),
                profile: "desktop".into(),
                palette: if is_origin_installer {
                    "origin-stone"
                } else {
                    "obsidian-cyan"
                }
                .into(),
                gpus_cache: Vec::new(),
                prime_cache: None,
                preseed_imported: false,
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
            &self.packages.add_input,
            &self.packages.nix_search_input,
            &self.packages.filter_input,
            &self.nix_profiles.custom_path,
            &self.nix_profiles.pkg_add,
            &self.nix_profiles.pkg_filter,
            &self.nix_profiles.wipe_older,
            &self.persist.path_input,
            &self.persist.search_input,
            &self.profiles.feature_search,
            &self.display.out_input,
            &self.display.mode_input,
            &self.display.pos_input,
            &self.display.scale_input,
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
        let doc = load_or_default_manifest(&self.cfg);
        let status = get_system_status(&self.cfg);
        let diff = get_manifest_diff(&self.cfg);
        let pkg_sync = compute_package_sync_for_config(&self.cfg, &doc);
        let history = crate::history::load_history(120);
        self.cached_shell = Some(ShellSnapshot {
            status,
            diff,
            doc,
            pkg_sync,
            history,
        });
        cx.notify();
    }

    pub fn cached_doc(&self) -> crate::json::JsonValue {
        self.cached_shell
            .as_ref()
            .map(|s| s.doc.clone())
            .unwrap_or_else(|| load_or_default_manifest(&self.cfg))
    }

    pub fn cached_history(&self) -> &[crate::history::OperationRecord] {
        self.cached_shell
            .as_ref()
            .map(|s| s.history.as_slice())
            .unwrap_or(&[])
    }

    pub fn cached_history_for_categories(
        &self,
        categories: &[&str],
        limit: usize,
    ) -> Vec<crate::history::OperationRecord> {
        self.cached_history()
            .iter()
            .filter(|r| categories.contains(&r.category.as_str()))
            .take(limit)
            .cloned()
            .collect()
    }

    pub fn switch_to_page(&mut self, page_id: &str, cx: &mut Context<Self>) {
        if self.installer_mode {
            return;
        }
        let target = if NAV_ITEMS.iter().any(|n| n.id == page_id) {
            page_id.to_string()
        } else {
            "overview".to_string()
        };
        self.active_page = target.clone();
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
            "overview" => {
                if (force_async || self.overview.telemetry.is_none())
                    && !self.overview.telemetry_loading
                {
                    self.trigger_async_overview_telemetry(cx);
                }
            }
            "lifecycle" => self.refresh_lifecycle_state(cx),
            "diagnostics" => {
                if (force_async || self.diag.report.is_none()) && !self.diag.loading {
                    self.trigger_async_diagnostics(false, false, false, None, cx);
                }
            }
            "intelligence" => self.refresh_intelligence_state(cx),
            "packages" => self.refresh_packages_state(cx),
            "nix_profiles" => {
                if (force_async || self.nix_profiles.snapshot.is_none())
                    && !self.nix_profiles.loading
                {
                    self.trigger_async_nix_profiles(None, cx);
                }
            }
            "persistence" => self.refresh_persistence_state(cx),
            "profiles" => self.refresh_profiles_state(cx),
            "display" => self.refresh_display_state(cx),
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
        self.status_banner = Some((ok, m));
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

    pub(super) fn infer_history_category(page: &str, summary: &str) -> &'static str {
        let lower = summary.to_ascii_lowercase();
        if page == "profiles" && (lower.contains("feature") || lower.contains("subsystem feature"))
        {
            return "features";
        }
        match page {
            "overview" => "system",
            "lifecycle" => "lifecycle",
            "diagnostics" => "diagnostics",
            "intelligence" => "intelligence",
            "snapshots" => "snapshots",
            "persistence" => "persistence",
            "packages" => "packages",
            "nix_profiles" => "nix_profiles",
            "profiles" => "profiles",
            "themes" => "themes",
            "display" => "display",
            "security" => "security",
            "settings" => "settings",
            "installer" => "installer",
            _ => "system",
        }
    }

    fn render_active_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.active_page.as_str() {
            "overview" => self.render_page_overview(window, cx),
            "lifecycle" => self.render_page_lifecycle(window, cx),
            "diagnostics" => self.render_page_diagnostics(window, cx),
            "intelligence" => self.render_page_intelligence(window, cx),
            "packages" => self.render_page_packages(window, cx),
            "nix_profiles" => self.render_page_nix_profiles(window, cx),
            "persistence" => self.render_page_persistence(window, cx),
            "profiles" => self.render_page_profiles(window, cx),
            "display" => self.render_page_display(window, cx),
            "themes" => self.render_page_themes(window, cx),
            "security" => self.render_page_security(window, cx),
            "snapshots" => self.render_page_snapshots(window, cx),
            "settings" => self.render_page_settings(window, cx),
            "installer" => self.render_page_installer(window, cx),
            _ => self.render_page_overview(window, cx),
        }
    }
}

impl Render for StrataApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens;
        let status_strip =
            self.status_banner.as_ref().map(|(ok, msg)| {
                div()
                    .w_full()
                    .min_w_0()
                    .flex_shrink_0()
                    .px(px(16.0))
                    .py(px(8.0))
                    .bg(if *ok { t.ok_bg } else { t.err_bg })
                    .border_b_1()
                    .border_color(if *ok { t.ok_border } else { t.err_border })
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(badge(
                                if *ok { "OK" } else { "ERROR" },
                                if *ok { BadgeTone::Ok } else { BadgeTone::Err },
                                &t,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(12.0))
                                    .line_height(px(17.0))
                                    .text_color(t.fg)
                                    .child(msg.clone()),
                            ),
                    )
                    .child(design_system::icon_btn("status-dismiss", "✕", &t).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.status_banner = None;
                            cx.notify();
                        }),
                    ))
            });

        let sub_nav = self.render_origin_subnav(cx);
        let page_body = self.render_active_page(window, cx);
        let modal = self.render_modal_overlay(cx);

        div()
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
                this.set_status(true, "Refreshed active workspace state.", cx);
            }))
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| {
                this.close_active_modal(cx);
            }))
            .on_action(cx.listener(|_, _: &QuitApp, _, cx| {
                cx.quit();
            }))
            .relative()
            .size_full()
            .bg(t.bg)
            .text_color(t.fg)
            .font_family("Inter")
            .flex()
            .flex_col()
            .child(self.render_header(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .flex()
                    .flex_row()
                    .when(self.sidebar_visible && !self.installer_mode, |d| {
                        d.child(self.render_sidebar(cx))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .h_full()
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .children(status_strip)
                            .child(
                                div()
                                    .id("workspace-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .min_w_0()
                                    .w_full()
                                    .overflow_y_scroll()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .px(px(24.0))
                                    .py(px(18.0))
                                    .child(
                                        div()
                                            .w_full()
                                            .max_w(px(1360.0))
                                            .min_w_0()
                                            .flex_shrink_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(14.0))
                                            .children(sub_nav)
                                            .child(page_body),
                                    ),
                            )
                            .when(self.console_visible, |d| d.child(self.render_console(cx))),
                    ),
            )
            .children(modal)
    }
}
