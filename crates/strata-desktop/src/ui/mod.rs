//! StrataOS Native GPUI Desktop Control Center & System Installer.
//!
//! Presentation layer built strictly on `gpui 0.2.2` while keeping all OS, NixOS,
//! storage, package, Nix profile, and installer logic inside `strata-core` and
//! domain service modules.

mod design_system;
mod page_diagnostics;
mod page_display;
mod page_installer;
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
mod state;
mod text_input;

use crate::config::AppConfig;
use crate::hardware::read_memory_telemetry;
use crate::history::clear_history;
use crate::installer::{
    execute_install_with_elevation, execute_repair_with_elevation, run_preflight,
};
use crate::lifecycle::{
    activate_closure, cancel_closure_preview, clean_system, get_manifest_diff, get_system_status,
    rebuild_direct, rollback_generation,
};
use crate::nix_profiles::{
    collect_nix_profiles_snapshot, profile_remove_package, profile_rollback,
    profile_upgrade_packages, profile_wipe_history,
};
use crate::packages::{
    compute_package_sync_for_config, search_nixpkgs, verify_declared_packages,
};
use crate::snapshot::{prune_snapshots, restore_snapshot_path};
use crate::state::{
    clear_packages, export_manifest_to_file, export_packages_to_file,
    export_profile_bundle_to_file, import_manifest_from_file, import_packages_from_file,
    import_profile_bundle_from_file, list_packages, load_or_default_manifest, remove_extra_user,
    remove_packages, restore_manifest_from_backup, set_profile, update_security_spec, clear_monitors,
    reset_feature_overrides, SaveOutcome, StateError,
};
use crate::telemetry::collect_overview_telemetry;
use crate::theme::{current_theme_id, get_theme, tokens_for_theme, DesignTokens};
use crate::VERSION;

use design_system::{
    badge, btn, empty_state, modal_shell, progress_bar, toggle_switch, BadgeTone, BtnVariant,
};
use gpui::{
    actions, div, prelude::*, px, size, AnyElement, App, Application, Bounds, Context, Entity,
    FocusHandle, Focusable, KeyBinding, MouseButton, PathPromptOptions, Window, WindowBounds,
    WindowOptions,
};
use state::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc;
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
            format!("StrataOS {} — System Installer", VERSION)
        } else {
            format!("StrataOS {} — Control Center", VERSION)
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
            move |_window, cx| {
                cx.new(|cx| StrataApp::new(cfg, initial_page, installer_mode, cx))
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
            let ent = cx.new(|cx| TextInput::new_with_value(cx, ph.to_string(), val.to_string(), t));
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

        let mut app = Self {
            cfg,
            tokens,
            active_theme_id,
            active_page: initial_page.clone(),
            installer_mode,
            sidebar_visible: !installer_mode,
            console_visible: true,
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
                current_step: 0,
                loading: false,
                preflight: None,
                job_active: false,
                job_started: None,
                job_elapsed_secs: None,
                job_ok: None,
                job_percent: 0,
                job_phase: "Ready to install".into(),
                job_detail: "Complete steps 1–5 to install StrataOS 2.0.".into(),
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
                hostname: mk_input("strata", "strata", cx),
                username: mk_input("user", "user", cx),
                pw1: mk_pw("Login password", cx),
                pw2: mk_pw("Confirm login password", cx),
                pw_hash_cache: String::new(),
                locale: mk_input("en_US.UTF-8", "en_US.UTF-8", cx),
                keyboard: mk_input("us", "us", cx),
                timezone: mk_input("UTC or Europe/Berlin", "UTC", cx),
                dns: "system".into(),
                profile: "desktop".into(),
                palette: "obsidian-cyan".into(),
                gpus_cache: Vec::new(),
                prime_cache: None,
                preseed_imported: false,
                mounts_cache: String::new(),
            },
        };

        app.mark_all_dirty();
        app.refresh_shell_snapshot(cx);
        app.refresh_page_state(&initial_page.clone(), false, cx);
        app
    }

    pub fn update_tokens(&mut self, palette_id: &str, cx: &mut Context<Self>) {
        self.active_theme_id = palette_id.to_string();
        let t = tokens_for_theme(get_theme(palette_id));
        self.tokens = t;

        // Propagate theme tokens into persistent TextInput entities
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
            "installer" => {
                if (force_async || self.installer.preflight.is_none())
                    && !self.installer.loading
                    && !self.installer.job_active
                {
                    self.trigger_async_preflight(None, cx);
                }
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

    fn infer_history_category(page: &str, summary: &str) -> &'static str {
        let lower = summary.to_ascii_lowercase();
        if page == "profiles" && (lower.contains("feature") || lower.contains("subsystem feature")) {
            return "features";
        }
        match page {
            "overview" => "system",
            "lifecycle" => "lifecycle",
            "diagnostics" => "diagnostics",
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

    pub fn run_save<F>(&mut self, clear_target: Option<Entity<TextInput>>, op: F, cx: &mut Context<Self>)
    where
        F: FnOnce() -> Result<SaveOutcome, StateError> + Send + 'static,
    {
        let origin_page = self.active_page.clone();
        let dry_run = self.cfg.dry_run.value;
        self.run_bg(
            op,
            move |this, res, cx| match res {
                Ok(out) => {
                    let cat = Self::infer_history_category(&origin_page, &out.message);
                    crate::history::record_operation(
                        cat,
                        "save",
                        &origin_page,
                        true,
                        out.dry_run,
                        &out.message,
                    );
                    if let Some(ent) = clear_target {
                        ent.update(cx, |i, cx| i.clear(cx));
                    }
                    this.mark_all_dirty();
                    this.refresh_shell_snapshot(cx);
                    let p = this.active_page.clone();
                    this.refresh_page_state(&p, true, cx);
                    this.set_status(true, out.message, cx);
                }
                Err(e) => {
                    let msg = e.to_string();
                    let cat = Self::infer_history_category(&origin_page, &msg);
                    crate::history::record_operation(cat, "save", &origin_page, false, dry_run, &msg);
                    this.set_status(false, msg, cx);
                }
            },
            cx,
        );
    }

    pub fn run_action<F>(
        &mut self,
        status_label: &str,
        apply_palette: Option<String>,
        refresh_pages: bool,
        op: F,
        cx: &mut Context<Self>,
    ) where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        let origin_page = self.active_page.clone();
        let action_lbl = status_label.to_string();
        let dry_run = self.cfg.dry_run.value;
        self.set_status(true, status_label, cx);
        self.run_bg(
            op,
            move |this, res, cx| match res {
                Ok(msg) => {
                    let cat = Self::infer_history_category(&origin_page, &msg);
                    crate::history::record_operation(
                        cat,
                        &action_lbl,
                        &origin_page,
                        true,
                        dry_run,
                        &msg,
                    );
                    if let Some(pal) = apply_palette {
                        this.update_tokens(&pal, cx);
                    }
                    if refresh_pages {
                        this.mark_all_dirty();
                        this.refresh_shell_snapshot(cx);
                        let p = this.active_page.clone();
                        this.refresh_page_state(&p, true, cx);
                    } else if let Some(ref mut sh) = this.cached_shell {
                        sh.history = crate::history::load_history(120);
                    }
                    this.set_status(true, msg, cx);
                }
                Err(e) => {
                    let cat = Self::infer_history_category(&origin_page, &e);
                    crate::history::record_operation(
                        cat,
                        &action_lbl,
                        &origin_page,
                        false,
                        dry_run,
                        &e,
                    );
                    if let Some(ref mut sh) = this.cached_shell {
                        sh.history = crate::history::load_history(120);
                    }
                    this.set_status(false, e, cx);
                }
            },
            cx,
        );
    }

    pub fn run_bg<T, W, A>(&mut self, work: W, apply: A, cx: &mut Context<Self>)
    where
        T: Send + 'static,
        W: FnOnce() -> T + Send + 'static,
        A: FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    {
        cx.spawn(async move |this, cx| {
            let res = cx.background_spawn(async move { work() }).await;
            let _ = this.update(cx, |app, cx| {
                apply(app, res, cx);
            });
        })
        .detach();
    }

    pub fn trigger_async_overview_telemetry(&mut self, cx: &mut Context<Self>) {
        if self.overview.telemetry_loading {
            return;
        }
        self.overview.telemetry_loading = true;
        let cfg = self.cfg.clone();
        cx.notify();
        self.run_bg(
            move || collect_overview_telemetry(&cfg),
            |this, tel, cx| {
                this.overview.telemetry = Some(tel);
                this.overview.telemetry_loading = false;
                cx.notify();
            },
            cx,
        );
    }

    pub fn trigger_async_diagnostics(
        &mut self,
        strict: bool,
        scan_unpersisted: bool,
        auto_fix: bool,
        status_msg: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if self.diag.loading {
            return;
        }
        self.diag.loading = true;
        self.append_console_line(if auto_fix {
            "Running auto-remediation & diagnostics..."
        } else if strict {
            "Running strict audit..."
        } else {
            "Running diagnostics..."
        });
        let cfg = self.cfg.clone();
        let done_msg = status_msg.map(str::to_string);
        let refresh_after = auto_fix;
        cx.notify();
        self.run_bg(
            move || crate::doctor::run_diagnostics(&cfg, scan_unpersisted, auto_fix),
            move |this, report, cx| {
                this.diag.loading = false;
                this.diag.report = Some(report.clone());
                if refresh_after {
                    this.mark_all_dirty();
                    this.refresh_shell_snapshot(cx);
                }
                if let Some(m) = done_msg {
                    if refresh_after {
                        crate::history::record_operation(
                            "diagnostics",
                            "auto-fix",
                            "diagnostics",
                            report.fail_count == 0,
                            this.cfg.dry_run.value,
                            &m,
                        );
                    }
                    this.set_status(true, m, cx);
                } else {
                    let msg = format!(
                        "Diagnostics complete: {} ok · {} warn · {} fail",
                        report.ok_count, report.warn_count, report.fail_count
                    );
                    if refresh_after {
                        crate::history::record_operation(
                            "diagnostics",
                            "auto-fix",
                            "diagnostics",
                            report.fail_count == 0,
                            this.cfg.dry_run.value,
                            &msg,
                        );
                    }
                    this.set_status(report.fail_count == 0, msg, cx);
                }
            },
            cx,
        );
    }

    pub fn trigger_async_nix_profiles(&mut self, msg: Option<&str>, cx: &mut Context<Self>) {
        if self.nix_profiles.loading {
            return;
        }
        self.nix_profiles.loading = true;
        let hint = self.nix_profiles.selected_profile_path.clone();
        let done_msg = msg.map(str::to_string);
        cx.notify();
        self.run_bg(
            move || collect_nix_profiles_snapshot(hint.as_deref()),
            move |this, snap, cx| {
                this.nix_profiles.loading = false;
                this.nix_profiles.selected_profile_path = Some(snap.selected_path.clone());
                this.nix_profiles.snapshot = Some(snap);
                if let Some(m) = done_msg {
                    this.set_status(true, m, cx);
                } else {
                    cx.notify();
                }
            },
            cx,
        );
    }

    pub fn trigger_async_preflight(&mut self, msg: Option<&str>, cx: &mut Context<Self>) {
        if self.installer.loading {
            return;
        }
        self.installer.loading = true;
        let cfg = self.cfg.clone();
        let done_msg = msg.map(str::to_string);
        cx.notify();
        self.run_bg(
            move || run_preflight(&cfg),
            move |this, pf, cx| {
                this.installer.loading = false;
                this.apply_preflight_report(&pf, cx);
                if let Some(m) = done_msg {
                    this.set_status(true, m, cx);
                } else {
                    cx.notify();
                }
            },
            cx,
        );
    }

    pub fn trigger_async_info_modal<F>(
        &mut self,
        title: &str,
        subtitle: &str,
        work: F,
        cx: &mut Context<Self>,
    ) where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        let title_s = title.to_string();
        let sub_s = subtitle.to_string();
        self.set_status(true, format!("Loading {}...", title_s), cx);
        self.run_bg(
            work,
            move |this, res, cx| match res {
                Ok(body) => {
                    this.active_modal = Some(ModalState::Info {
                        title: title_s,
                        subtitle: sub_s,
                        body,
                    });
                    cx.notify();
                }
                Err(e) => this.set_status(false, e, cx),
            },
            cx,
        );
    }

    pub fn trigger_async_package_search(&mut self, cx: &mut Context<Self>) {
        let trimmed = self.packages.nix_search_input.read(cx).text().trim().to_string();
        if trimmed.len() < 2 {
            self.set_status(false, "Enter at least 2 characters to search nixpkgs.", cx);
            return;
        }
        self.packages.search_seq = self.packages.search_seq.wrapping_add(1);
        let seq = self.packages.search_seq;
        self.packages.search_loading = true;
        self.packages.last_search_query = trimmed.clone();
        self.packages.last_search_error = None;
        let cfg = self.cfg.clone();
        cx.notify();
        self.run_bg(
            move || search_nixpkgs(&cfg, &trimmed, 30),
            move |this, res, cx| {
                if this.packages.search_seq != seq {
                    return;
                }
                this.packages.search_loading = false;
                match res {
                    Ok(hits) => {
                        this.packages.last_search_hits = hits;
                        this.packages.last_search_error = None;
                    }
                    Err(e) => {
                        this.packages.last_search_hits.clear();
                        this.packages.last_search_error = Some(e);
                    }
                }
                cx.notify();
            },
            cx,
        );
    }

    pub fn trigger_async_package_verify(&mut self, cx: &mut Context<Self>) {
        let doc = load_or_default_manifest(&self.cfg);
        let pkgs = list_packages(&doc);
        if pkgs.is_empty() {
            self.set_status(false, "No declared extraPackages to verify.", cx);
            return;
        }
        self.packages.verify_seq = self.packages.verify_seq.wrapping_add(1);
        let seq = self.packages.verify_seq;
        self.packages.verify_loading = true;
        let cfg = self.cfg.clone();
        self.set_status(
            true,
            format!("Verifying {} declared package attribute(s)...", pkgs.len()),
            cx,
        );
        self.run_bg(
            move || verify_declared_packages(&cfg, &pkgs),
            move |this, res, cx| {
                if this.packages.verify_seq != seq {
                    return;
                }
                this.packages.verify_loading = false;
                match res {
                    Ok(infos) => {
                        let mut issues = 0usize;
                        for info in infos {
                            if info.status.is_issue() {
                                issues += 1;
                            }
                            this.packages.verify_cache.insert(info.attr.clone(), info);
                        }
                        let msg = if issues == 0 {
                            "All declared extraPackages verified cleanly against locked nixpkgs."
                                .into()
                        } else {
                            format!(
                                "Verification flagged {} invalid or broken package attribute(s).",
                                issues
                            )
                        };
                        this.set_status(issues == 0, msg, cx);
                    }
                    Err(e) => this.set_status(false, e, cx),
                }
            },
            cx,
        );
    }

    pub fn spawn_worker<F>(&mut self, title: &str, task: F, cx: &mut Context<Self>)
    where
        F: FnOnce(mpsc::Sender<WorkerMsg>) + Send + 'static,
    {
        if self.worker_busy {
            self.set_status(false, "A background task is already running.", cx);
            return;
        }
        self.worker_busy = true;
        self.worker_title = title.to_string();
        self.worker_detail = title.to_string();
        self.worker_progress = Some(0.0);
        self.console_visible = true;
        self.console_expanded = true;
        self.append_console_line(&format!("=== {} ===", title));
        cx.notify();

        let origin_page = self.active_page.clone();
        let worker_title_for_hist = title.to_string();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || task(tx));

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(65))
                    .await;
                let mut msgs = Vec::new();
                let mut disconnected = false;
                loop {
                    match rx.try_recv() {
                        Ok(m) => msgs.push(m),
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
                let mut stop = false;
                let _ = this.update(cx, |app, cx| {
                    let mut saw_terminal = false;
                    for msg in msgs {
                        match msg {
                            WorkerMsg::Progress(ev) => {
                                app.worker_progress = Some((ev.percent.min(100) as f32) / 100.0);
                                app.worker_detail = format!("{} — {}", ev.phase, ev.detail);
                                if let Some(ref line) = ev.log_line {
                                    app.append_console_line(line);
                                }
                                if app.installer.job_active {
                                    app.on_installer_progress_ev(&ev);
                                }
                            }
                            WorkerMsg::PreviewReady(prev) => {
                                app.worker_busy = false;
                                app.worker_progress = None;
                                app.worker_title = "Idle".into();
                                let boot_only = app.lifecycle.boot_only;
                                app.active_modal = Some(ModalState::ClosurePreview {
                                    preview: prev,
                                    boot_only,
                                });
                                saw_terminal = true;
                                stop = true;
                            }
                            WorkerMsg::Finished { ok, summary } => {
                                let cat = Self::infer_history_category(&origin_page, &summary);
                                crate::history::record_operation(
                                    cat,
                                    &worker_title_for_hist,
                                    &origin_page,
                                    ok,
                                    app.cfg.dry_run.value,
                                    &summary,
                                );
                                app.worker_busy = false;
                                app.worker_progress = None;
                                app.worker_title = "Idle".into();
                                if app.installer.job_active {
                                    app.on_installer_finished_ev(ok, &summary);
                                }
                                app.mark_all_dirty();
                                app.refresh_shell_snapshot(cx);
                                let p = app.active_page.clone();
                                app.refresh_page_state(&p, true, cx);
                                app.set_status(ok, summary, cx);
                                saw_terminal = true;
                                stop = true;
                            }
                        }
                    }
                    if disconnected && !saw_terminal {
                        if app.worker_busy {
                            app.worker_busy = false;
                            app.worker_progress = None;
                            app.worker_title = "Idle".into();
                        }
                        if app.installer.job_active {
                            app.on_installer_finished_ev(
                                false,
                                "Background worker terminated unexpectedly before reporting completion. Check /tmp/strata-install.log.",
                            );
                        }
                        stop = true;
                    } else if !stop && app.installer.job_active {
                        if let Some(t0) = app.installer.job_started {
                            let elapsed = t0.elapsed().as_secs_f64();
                            let prev_sec = app.installer.job_elapsed_secs.unwrap_or(-1.0).floor();
                            if elapsed.floor() != prev_sec {
                                app.installer.job_elapsed_secs = Some(elapsed);
                            }
                        }
                    }
                    cx.notify();
                });
                if stop || disconnected {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn prompt_open_path(
        &mut self,
        title: &str,
        target: PathTarget,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(title.to_string().into()),
        });
        let title_s = title.to_string();
        cx.spawn(async move |this, cx| match rx.await {
            Ok(Ok(Some(paths))) => {
                if let Some(p) = paths.into_iter().next() {
                    let _ = this.update(cx, |app, cx| app.handle_picked_path(target, p, cx));
                }
            }
            Ok(Ok(None)) => {}
            Ok(Err(_)) | Err(_) => {
                let _ = this.update(cx, |app, cx| {
                    app.open_path_fallback_modal(&title_s, "", false, target, cx);
                });
            }
        })
        .detach();
    }

    pub fn prompt_save_path(
        &mut self,
        title: &str,
        suggested_name: &str,
        target: PathTarget,
        cx: &mut Context<Self>,
    ) {
        let dir = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let rx = cx.prompt_for_new_path(&dir, Some(suggested_name));
        let title_s = title.to_string();
        let default_path = dir.join(suggested_name).display().to_string();
        cx.spawn(async move |this, cx| match rx.await {
            Ok(Ok(Some(p))) => {
                let _ = this.update(cx, |app, cx| app.handle_picked_path(target, p, cx));
            }
            Ok(Ok(None)) => {}
            Ok(Err(_)) | Err(_) => {
                let _ = this.update(cx, |app, cx| {
                    app.open_path_fallback_modal(&title_s, &default_path, true, target, cx);
                });
            }
        })
        .detach();
    }

    fn open_path_fallback_modal(
        &mut self,
        title: &str,
        initial: &str,
        is_save: bool,
        target: PathTarget,
        cx: &mut Context<Self>,
    ) {
        let t = self.tokens;
        let input = cx.new(|cx| {
            TextInput::new_with_value(cx, "/path/to/file.json", initial.to_string(), t)
        });
        cx.subscribe(&input, move |this, _, ev: &TextInputEvent, cx| match ev {
            TextInputEvent::Changed(_) => cx.notify(),
            TextInputEvent::Submit(raw) => {
                let trimmed = raw.trim();
                this.active_modal = None;
                if !trimmed.is_empty() {
                    this.handle_picked_path(target, PathBuf::from(trimmed), cx);
                } else {
                    cx.notify();
                }
            }
        })
        .detach();
        self.active_modal = Some(ModalState::PathPrompt {
            title: title.to_string(),
            subtitle: "Desktop file portal unavailable — enter file path manually:".into(),
            is_save,
            input,
            target,
        });
        cx.notify();
    }

    fn handle_picked_path(&mut self, target: PathTarget, path: PathBuf, cx: &mut Context<Self>) {
        let cfg = self.cfg.clone();
        match target {
            PathTarget::ImportProfilePreset => {
                self.run_save(None, move || import_profile_bundle_from_file(&cfg, &path), cx);
            }
            PathTarget::ExportProfilePreset => {
                self.run_action(
                    "Exporting profile & feature preset...",
                    None,
                    false,
                    move || export_profile_bundle_to_file(&cfg, &path),
                    cx,
                );
            }
            PathTarget::ImportPackages => {
                self.run_save(None, move || import_packages_from_file(&cfg, &path), cx);
            }
            PathTarget::ExportPackages => {
                self.run_action(
                    "Exporting declared package list...",
                    None,
                    false,
                    move || export_packages_to_file(&cfg, &path),
                    cx,
                );
            }
            PathTarget::ImportManifest => {
                self.run_save(None, move || import_manifest_from_file(&cfg, &path), cx);
            }
            PathTarget::ExportManifest => {
                self.run_action(
                    "Exporting manifest JSON...",
                    None,
                    false,
                    move || export_manifest_to_file(&cfg, &path).map_err(|e| e.to_string()),
                    cx,
                );
            }
            PathTarget::ImportPreseed => {
                self.import_preseed_from_path(&path, cx);
            }
            PathTarget::ExportPreseed => {
                let wiz = self.read_installer_wizard_state(cx);
                let disp = path.display().to_string();
                self.run_action(
                    "Hashing password & exporting preseed JSON...",
                    None,
                    false,
                    move || {
                        wiz.export_preseed_file(&path)?;
                        Ok(format!(
                            "Exported Schema v2 preseed to {} (mode 0600, plaintext passwords omitted).",
                            disp
                        ))
                    },
                    cx,
                );
            }
        }
    }

    pub fn open_confirm(
        &mut self,
        title: impl Into<String>,
        message: impl Into<String>,
        detail: Option<String>,
        confirm_label: impl Into<String>,
        danger: bool,
        action: ConfirmAction,
        cx: &mut Context<Self>,
    ) {
        self.active_modal = Some(ModalState::Confirm {
            title: title.into(),
            message: message.into(),
            detail,
            confirm_label: confirm_label.into(),
            danger,
            action,
        });
        cx.notify();
    }

    fn execute_confirm_action(&mut self, action: ConfirmAction, cx: &mut Context<Self>) {
        let cfg = self.cfg.clone();
        match action {
            ConfirmAction::RestoreManifestBackup => {
                self.run_save(None, move || restore_manifest_from_backup(&cfg), cx);
            }
            ConfirmAction::ClearHistory => {
                let _ = clear_history();
                if let Some(ref mut sh) = self.cached_shell {
                    sh.history.clear();
                }
                self.set_status(true, "Cleared Control Center operation history.", cx);
            }
            ConfirmAction::DirectRebuild { boot_only } => {
                self.spawn_worker(
                    "Running nixos-rebuild...",
                    move |tx| {
                        let res = rebuild_direct(&cfg, boot_only, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished { ok: true, summary: m },
                            Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::RollbackSystem { generation } => {
                self.spawn_worker(
                    "Rolling back system generation...",
                    move |tx| {
                        let res = rollback_generation(&cfg, generation, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished { ok: true, summary: m },
                            Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::CleanSystem {
                mode,
                keep_count,
                since,
                optimise,
            } => {
                let ret = if mode == 0 {
                    crate::lifecycle::CleanRetention::KeepCount(keep_count)
                } else {
                    crate::lifecycle::CleanRetention::KeepSince(since)
                };
                self.spawn_worker(
                    "Pruning generations & Nix store...",
                    move |tx| {
                        let res = clean_system(&cfg, ret, optimise, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished { ok: true, summary: m },
                            Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::AutoRemediateDrift => {
                self.trigger_async_diagnostics(true, false, true, None, cx);
            }
            ConfirmAction::RemovePackages { packages } => {
                self.run_save(None, move || remove_packages(&cfg, &packages), cx);
            }
            ConfirmAction::ClearAllPackages => {
                self.run_save(None, move || clear_packages(&cfg), cx);
            }
            ConfirmAction::UpgradeAllProfilePackages { name, path } => {
                self.spawn_worker(
                    &format!("Upgrading packages in Nix profile '{}'...", name),
                    move |tx| {
                        let res = profile_upgrade_packages(&cfg, &path, None, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished { ok: true, summary: m },
                            Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::RemoveProfilePackage {
                name: _,
                path,
                element,
            } => {
                self.spawn_worker(
                    &format!("Removing '{}' from Nix profile...", element),
                    move |tx| {
                        let res = profile_remove_package(&cfg, &path, &element, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished { ok: true, summary: m },
                            Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::RollbackNixProfile {
                name,
                path,
                generation,
            } => {
                self.spawn_worker(
                    &format!("Rolling back Nix profile '{}'...", name),
                    move |tx| {
                        let res = profile_rollback(&cfg, &path, generation, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished { ok: true, summary: m },
                            Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::WipeProfileHistory {
                name,
                path,
                older_than,
            } => {
                self.spawn_worker(
                    &format!("Pruning history for '{}'...", name),
                    move |tx| {
                        let res = profile_wipe_history(
                            &cfg,
                            &path,
                            older_than.as_deref(),
                            &mut |ev| {
                                let _ = tx.send(WorkerMsg::Progress(ev));
                            },
                        );
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished { ok: true, summary: m },
                            Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::SwitchToServerProfile => {
                self.run_save(None, move || set_profile(&cfg, "server"), cx);
            }
            ConfirmAction::ResetFeatureOverrides => {
                self.run_save(None, move || reset_feature_overrides(&cfg), cx);
            }
            ConfirmAction::ClearMonitors => {
                self.run_save(None, move || clear_monitors(&cfg), cx);
            }
            ConfirmAction::SaveSecurityPolicy { spec } => {
                self.run_save(None, move || update_security_spec(&cfg, &spec), cx);
            }
            ConfirmAction::RemoveExtraUser { username } => {
                self.run_save(None, move || remove_extra_user(&cfg, &username), cx);
            }
            ConfirmAction::PruneSnapshots { keep } => {
                self.run_action(
                    "Pruning old Btrfs snapshots...",
                    None,
                    true,
                    move || prune_snapshots(&cfg, keep),
                    cx,
                );
            }
            ConfirmAction::RestoreSnapshotPath { snapshot, rel_path } => {
                self.run_action(
                    "Restoring path from Btrfs snapshot...",
                    None,
                    false,
                    move || restore_snapshot_path(&cfg, &snapshot, &rel_path),
                    cx,
                );
            }
            ConfirmAction::RepairTarget { target_root } => {
                self.prepare_installer_job("Repairing Existing Target...");
                self.spawn_worker(
                    "Repairing target installation...",
                    move |tx| {
                        let res = execute_repair_with_elevation(&cfg, &target_root, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished { ok: true, summary: m },
                            Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::ExecuteInstall { wiz } => {
                self.prepare_installer_job(&format!("Installing StrataOS onto {}...", wiz.disk));
                self.spawn_worker(
                    "Installing StrataOS 2.0...",
                    move |tx| {
                        let res = match wiz.to_preseed_doc() {
                            Ok(doc) => execute_install_with_elevation(
                                &cfg,
                                &doc,
                                &wiz.target_root,
                                &mut |ev| {
                                    let _ = tx.send(WorkerMsg::Progress(ev));
                                },
                            ),
                            Err(errs) => Err(errs.join("\n")),
                        };
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished { ok: true, summary: m },
                            Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::RebootSystem => {
                if self.cfg.dry_run.value {
                    self.set_status(
                        true,
                        "[Simulation Mode] Would execute `systemctl reboot`.",
                        cx,
                    );
                } else {
                    match std::process::Command::new("systemctl").arg("reboot").spawn() {
                        Ok(_) => self.set_status(true, "Initiating system reboot...", cx),
                        Err(e) => self.set_status(
                            false,
                            format!("Failed to initiate reboot via `systemctl reboot`: {}", e),
                            cx,
                        ),
                    }
                }
            }
        }
    }

    fn command_palette_rows(query: &str) -> Vec<(String, String, String, String)> {
        let q = query.trim().to_ascii_lowercase();
        let mut rows: Vec<(String, String, String, String)> = Vec::new();
        for item in NAV_ITEMS {
            let hay = format!("{} {} {}", item.title, item.group, item.keywords)
                .to_ascii_lowercase();
            if q.is_empty() || hay.contains(&q) {
                rows.push((
                    item.title.to_string(),
                    item.group.to_string(),
                    format!("jump:{}", item.id),
                    item.id.to_string(),
                ));
            }
        }
        for (title, sub, action_id) in [
            ("Run Health Audit", "Diagnostics & Drift", "act:health"),
            ("Build & Preview Closure", "System Lifecycle", "act:rebuild"),
            ("Refresh Nix Profiles", "Nix Profiles", "act:nix_profiles"),
            ("Hardware Preflight Scan", "System Installer", "act:preflight"),
        ] {
            if q.is_empty()
                || title.to_ascii_lowercase().contains(&q)
                || sub.to_ascii_lowercase().contains(&q)
            {
                rows.push((
                    title.into(),
                    sub.into(),
                    action_id.into(),
                    action_id.into(),
                ));
            }
        }
        rows
    }

    fn execute_palette_target(&mut self, target: &str, cx: &mut Context<Self>) {
        self.active_modal = None;
        match target {
            "act:health" => {
                self.switch_to_page("diagnostics", cx);
                self.trigger_async_diagnostics(false, false, false, None, cx);
            }
            "act:rebuild" => self.switch_to_page("lifecycle", cx),
            "act:nix_profiles" => {
                self.switch_to_page("nix_profiles", cx);
                self.trigger_async_nix_profiles(None, cx);
            }
            "act:preflight" => {
                self.switch_to_page("installer", cx);
                self.trigger_async_preflight(None, cx);
            }
            page => self.switch_to_page(page, cx),
        }
    }

    fn close_active_modal(&mut self, cx: &mut Context<Self>) {
        if let Some(modal) = self.active_modal.take() {
            if let ModalState::ClosurePreview { preview, .. } = modal {
                cancel_closure_preview(&preview);
                self.set_status(true, "Discarded staged closure build.", cx);
                return;
            }
            cx.notify();
        }
    }

    fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.installer_mode {
            return;
        }
        let t = self.tokens;
        let query = cx.new(|cx| {
            TextInput::new(cx, "Type workspace name or command (Enter to run)...", t)
        });
        cx.subscribe(&query, |this, _, ev: &TextInputEvent, cx| match ev {
            TextInputEvent::Changed(_) => cx.notify(),
            TextInputEvent::Submit(raw) => {
                let rows = Self::command_palette_rows(raw);
                if let Some((_, _, _, target)) = rows.into_iter().next() {
                    this.execute_palette_target(&target, cx);
                }
            }
        })
        .detach();
        let fh = query.read(cx).focus_handle.clone();
        self.active_modal = Some(ModalState::CommandPalette { query });
        window.focus(&fh);
        cx.notify();
    }

    fn toggle_console(&mut self, cx: &mut Context<Self>) {
        if !self.console_visible {
            self.console_visible = true;
            self.console_expanded = true;
        } else {
            self.console_expanded = !self.console_expanded;
        }
        cx.notify();
    }

    fn render_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let page_title = NAV_ITEMS
            .iter()
            .find(|n| n.id == self.active_page)
            .map(|n| n.title)
            .unwrap_or("Overview");

        let (sync_label, sync_tone) = match &self.cached_shell {
            Some(s) => match &s.diff {
                Ok(d) => match d.pending_state {
                    crate::lifecycle::PendingState::RebuildNeeded => {
                        (format!("{} pending", d.changes.len().max(1)), BadgeTone::Warn)
                    }
                    crate::lifecycle::PendingState::RebootRequired => {
                        ("Reboot staged".into(), BadgeTone::Warn)
                    }
                    crate::lifecycle::PendingState::Synced => ("Synced".into(), BadgeTone::Ok),
                    crate::lifecycle::PendingState::NoBaseline => ("Baseline".into(), BadgeTone::Info),
                },
                Err(_) => ("Check error".into(), BadgeTone::Err),
            },
            None => ("Loading...".into(), BadgeTone::Muted),
        };

        div()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .overflow_hidden()
            .h(px(46.0))
            .px(px(12.0))
            .bg(t.header_bg)
            .border_b_1()
            .border_color(t.hairline)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .when(!self.installer_mode, |d| {
                        d.child(
                            design_system::icon_btn("hdr-sidebar-toggle", "☰", &t).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.sidebar_visible = !this.sidebar_visible;
                                    cx.notify();
                                }),
                            ),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.fg)
                                    .child("StrataOS"),
                            )
                            .child(div().text_size(px(12.0)).text_color(t.fg_muted).child("/"))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(t.fg_muted)
                                    .child(page_title),
                            ),
                    ),
            )
            .when(!self.installer_mode, |d| {
                d.child(
                    div()
                        .id("hdr-cmd-palette")
                        .flex_1()
                        .max_w(px(300.0))
                        .min_w(px(90.0))
                        .h(px(30.0))
                        .px(px(10.0))
                        .overflow_hidden()
                        .rounded(px(6.0))
                        .bg(t.inset_bg)
                        .border_1()
                        .border_color(t.hairline)
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.hover_wash).border_color(t.hairline_strong))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_command_palette(window, cx);
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(12.0))
                                .text_color(t.fg_muted)
                                .child("Jump to workspace or action..."),
                        )
                        .child(design_system::code_pill("Ctrl+K", &t).text_size(px(10.0))),
                )
            })
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .when(self.installer_mode, |d| {
                        let mem = read_memory_telemetry().format_compact();
                        d.child(design_system::code_pill(mem, &t))
                    })
                    .when(!self.installer_mode, |d| {
                        d.child(
                            div()
                                .id("hdr-sync-pill")
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.switch_to_page("lifecycle", cx);
                                }))
                                .child(badge(sync_label, sync_tone, &t)),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(999.0))
                            .bg(if self.cfg.dry_run.value { t.warn_bg } else { t.inset_bg })
                            .border_1()
                            .border_color(if self.cfg.dry_run.value {
                                t.warn_border
                            } else {
                                t.hairline
                            })
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(if self.cfg.dry_run.value {
                                        t.warn_fg
                                    } else {
                                        t.fg_muted
                                    })
                                    .child("Simulation"),
                            )
                            .child(toggle_switch(
                                "hdr-dry-run-sw",
                                self.cfg.dry_run.value,
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    let next = !this.cfg.dry_run.value;
                                    this.cfg.dry_run.set(next, strata_core::config::Origin::Override);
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
                            )),
                    )
                    .child(
                        design_system::icon_btn("hdr-console-toggle", ">_", &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.toggle_console(cx);
                            }),
                        ),
                    )
                    .child(
                        design_system::icon_btn("hdr-refresh", "↻", &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.mark_all_dirty();
                                this.refresh_shell_snapshot(cx);
                                let p = this.active_page.clone();
                                this.refresh_page_state(&p, true, cx);
                                this.set_status(true, "Refreshed active workspace state.", cx);
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let meta_txt = match &self.cached_shell {
            Some(s) => format!(
                "{} · {} · gen {}",
                s.status.profile, s.status.palette, s.status.current_generation
            ),
            None => "Loading...".into(),
        };

        let pending_badge = self.cached_shell.as_ref().and_then(|s| match &s.diff {
            Ok(d) if d.pending_state == crate::lifecycle::PendingState::RebuildNeeded => Some((
                format!("{}", d.changes.len().max(1)),
                BadgeTone::Warn,
            )),
            _ => None,
        });
        let pkg_count_badge = self.cached_shell.as_ref().map(|s| {
            let n = list_packages(&s.doc).len();
            (format!("{}", n), BadgeTone::Info)
        });
        let diag_badge = self.diag.report.as_ref().and_then(|r| {
            if r.fail_count > 0 {
                Some((format!("{}!", r.fail_count), BadgeTone::Err))
            } else if r.warn_count > 0 {
                Some((format!("{}", r.warn_count), BadgeTone::Warn))
            } else {
                None
            }
        });
        let nix_badge = self.nix_profiles.snapshot.as_ref().map(|s| {
            let broken = s
                .profiles
                .iter()
                .any(|p| p.format == crate::nix_profiles::ProfileFormat::Broken);
            (
                format!("{}", s.profiles.len()),
                if broken { BadgeTone::Err } else { BadgeTone::Info },
            )
        });

        div()
            .w(px(236.0))
            .flex_shrink_0()
            .h_full()
            .bg(t.sidebar_bg)
            .border_r_1()
            .border_color(t.hairline)
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(14.0))
                    .py(px(12.0))
                    .border_b_1()
                    .border_color(t.hairline)
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(t.fg)
                            .child(format!("StrataOS {}", VERSION)),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(t.fg_muted)
                            .child(meta_txt),
                    ),
            )
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .children(NAV_GROUPS.iter().map(|&group| {
                        let items: Vec<&NavItem> =
                            NAV_ITEMS.iter().filter(|i| i.group == group).collect();
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .px(px(8.0))
                                    .pt(px(10.0))
                                    .pb(px(4.0))
                                    .text_size(px(10.0))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.fg_muted)
                                    .child(group),
                            )
                            .children(items.into_iter().map(|item| {
                                let active = self.active_page == item.id;
                                let pid = item.id;
                                let item_badge = match item.id {
                                    "lifecycle" => pending_badge.clone(),
                                    "packages" => pkg_count_badge.clone(),
                                    "diagnostics" => diag_badge.clone(),
                                    "nix_profiles" => nix_badge.clone(),
                                    _ => None,
                                };
                                div()
                                    .id(gpui::SharedString::from(format!("nav-{}", item.id)))
                                    .w_full()
                                    .px(px(9.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .bg(if active { t.primary_soft } else { t.sidebar_bg })
                                    .border_1()
                                    .border_color(if active {
                                        t.primary_border
                                    } else {
                                        t.sidebar_bg
                                    })
                                    .hover({
                                        let hw = t.hover_wash;
                                        move |s| if active { s } else { s.bg(hw) }
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.switch_to_page(pid, cx);
                                    }))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .w(px(14.0))
                                                    .flex_shrink_0()
                                                    .text_size(px(12.0))
                                                    .text_color(if active {
                                                        t.primary
                                                    } else {
                                                        t.fg_muted
                                                    })
                                                    .child(item.icon_glyph),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .text_size(px(12.5))
                                                    .font_weight(if active {
                                                        gpui::FontWeight::SEMIBOLD
                                                    } else {
                                                        gpui::FontWeight::MEDIUM
                                                    })
                                                    .text_color(if active { t.primary } else { t.fg })
                                                    .child(item.title),
                                            ),
                                    )
                                    .children(
                                        item_badge.map(|(txt, tone)| badge(txt, tone, &t)),
                                    )
                            }))
                    })),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(12.0))
                    .py(px(8.0))
                    .border_t_1()
                    .border_color(t.hairline)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(11.0))
                            .text_color(t.fg_muted)
                            .child(if self.worker_busy {
                                format!("Worker: {}", self.worker_title)
                            } else {
                                "Console: Idle".into()
                            }),
                    )
                    .child(
                        design_system::icon_btn("sb-console-btn", ">_", &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.toggle_console(cx);
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn render_console(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        div()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .bg(t.surface)
            .border_t_1()
            .border_color(t.hairline)
            .px(px(14.0))
            .py(px(6.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(badge(
                                if self.worker_busy { "RUNNING" } else { "CONSOLE" },
                                if self.worker_busy {
                                    BadgeTone::Info
                                } else {
                                    BadgeTone::Muted
                                },
                                &t,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_size(px(11.5))
                                    .text_color(t.fg_muted)
                                    .child(self.worker_detail.clone()),
                            ),
                    )
                    .children(self.worker_progress.map(|frac| {
                        div().w(px(160.0)).flex_shrink_0().child(progress_bar(frac, None, &t))
                    }))
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                btn(
                                    "con-expand",
                                    if self.console_expanded {
                                        "Hide Log"
                                    } else {
                                        "Show Log"
                                    },
                                    BtnVariant::ChipIdle,
                                    false,
                                    &t,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.console_expanded = !this.console_expanded;
                                    cx.notify();
                                })),
                            )
                            .child(
                                btn("con-clear", "Clear", BtnVariant::ChipIdle, false, &t)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.console_lines.clear();
                                        this.worker_detail = "Ready".into();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                design_system::icon_btn("con-hide", "✕", &t).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.console_visible = false;
                                        cx.notify();
                                    }),
                                ),
                            ),
                    ),
            )
            .when(self.console_expanded, |d| {
                let start = self.console_lines.len().saturating_sub(140);
                let tail: Vec<String> = self.console_lines.iter().skip(start).cloned().collect();
                d.child(
                    div()
                        .id("console-log-scroll")
                        .w_full()
                        .h(px(150.0))
                        .overflow_y_scroll()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(t.console_bg)
                        .border_1()
                        .border_color(t.hairline)
                        .font_family("JetBrains Mono")
                        .text_size(px(11.0))
                        .text_color(t.fg)
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .when(tail.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_color(t.fg_muted)
                                    .child("Operation logs appear here."),
                            )
                        })
                        .children(tail.into_iter().map(|ln| div().w_full().min_w_0().flex_shrink_0().child(ln))),
                )
            })
            .into_any_element()
    }

    fn render_modal_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let modal = self.active_modal.as_ref()?;
        let t = self.tokens;

        let card = match modal {
            ModalState::Confirm {
                title,
                message,
                detail,
                confirm_label,
                danger,
                action,
            } => {
                let action_clone = action.clone();
                let body = div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(div().text_size(px(13.0)).text_color(t.fg).child(message.clone()))
                    .children(detail.as_ref().map(|det| {
                        div()
                            .id("confirm-detail-scroll")
                            .w_full()
                            .min_w_0()
                            .max_h(px(240.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .p(px(10.0))
                            .rounded(px(6.0))
                            .bg(t.inset_bg)
                            .border_1()
                            .border_color(t.hairline)
                            .font_family("JetBrains Mono")
                            .text_size(px(11.5))
                            .text_color(t.fg_muted)
                            .child(div().w_full().min_w_0().flex_shrink_0().child(det.clone()))
                    }))
                    .into_any_element();
                let footer = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        btn("modal-cancel", "Cancel", BtnVariant::Secondary, false, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.active_modal = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        btn(
                            "modal-confirm",
                            confirm_label.clone(),
                            if *danger {
                                BtnVariant::Danger
                            } else {
                                BtnVariant::Primary
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.active_modal = None;
                            this.execute_confirm_action(action_clone.clone(), cx);
                        })),
                    )
                    .into_any_element();
                modal_shell(title.clone(), None, 540.0, &t, body, footer)
            }
            ModalState::Info {
                title,
                subtitle,
                body,
            } => {
                let body_el = div()
                    .id("info-modal-scroll")
                    .w_full()
                    .min_w_0()
                    .max_h(px(460.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .p(px(12.0))
                    .rounded(px(6.0))
                    .bg(t.inset_bg)
                    .border_1()
                    .border_color(t.hairline)
                    .font_family("JetBrains Mono")
                    .text_size(px(11.5))
                    .text_color(t.fg)
                    .child(div().w_full().min_w_0().flex_shrink_0().child(body.clone()))
                    .into_any_element();
                let footer = btn("info-close", "Close", BtnVariant::Primary, false, &t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.active_modal = None;
                        cx.notify();
                    }))
                    .into_any_element();
                modal_shell(
                    title.clone(),
                    Some(subtitle.as_str()),
                    740.0,
                    &t,
                    body_el,
                    footer,
                )
            }
            ModalState::ClosurePreview { preview, boot_only } => {
                let prev_clone = preview.clone();
                let prev_cancel = preview.clone();
                let bo = *boot_only;
                let summary_body = if preview.closure_diff.trim().is_empty() {
                    "(No closure delta between running system and built configuration.)".into()
                } else {
                    preview.closure_diff.clone()
                };
                let body = div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(badge(
                                if bo { "BOOT ONLY" } else { "LIVE SWITCH" },
                                if bo { BadgeTone::Warn } else { BadgeTone::Ok },
                                &t,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(180.0))
                                    .font_family("JetBrains Mono")
                                    .text_size(px(11.5))
                                    .text_color(t.fg_muted)
                                    .child(preview.store_path.display().to_string()),
                            ),
                    )
                    .child(
                        div()
                            .id("closure-diff-scroll")
                            .w_full()
                            .min_w_0()
                            .max_h(px(400.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .p(px(10.0))
                            .rounded(px(6.0))
                            .bg(t.inset_bg)
                            .border_1()
                            .border_color(t.hairline)
                            .font_family("JetBrains Mono")
                            .text_size(px(11.5))
                            .text_color(t.fg)
                            .child(div().w_full().min_w_0().flex_shrink_0().child(summary_body)),
                    )
                    .into_any_element();
                let footer = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        btn("prev-cancel", "Discard Build", BtnVariant::Secondary, false, &t)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cancel_closure_preview(&prev_cancel);
                                this.active_modal = None;
                                this.set_status(true, "Discarded staged closure build.", cx);
                            })),
                    )
                    .child(
                        btn(
                            "prev-activate",
                            if bo {
                                "Set Boot Entry"
                            } else {
                                "Activate & Switch"
                            },
                            BtnVariant::Primary,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let cfg = this.cfg.clone();
                            let p = prev_clone.clone();
                            this.active_modal = None;
                            this.spawn_worker(
                                if bo {
                                    "Setting next-boot NixOS configuration..."
                                } else {
                                    "Switching running NixOS configuration..."
                                },
                                move |tx| {
                                    let res = activate_closure(&cfg, &p, &mut |ev| {
                                        let _ = tx.send(WorkerMsg::Progress(ev));
                                    });
                                    let _ = tx.send(match res {
                                        Ok(m) => WorkerMsg::Finished { ok: true, summary: m },
                                        Err(e) => WorkerMsg::Finished { ok: false, summary: e },
                                    });
                                },
                                cx,
                            );
                        })),
                    )
                    .into_any_element();
                modal_shell(
                    "Closure Build Preview & Package Diff",
                    Some("Built once before activation — review added, removed, and upgraded packages"),
                    760.0,
                    &t,
                    body,
                    footer,
                )
            }
            ModalState::CommandPalette { query } => {
                let raw_q = query.read(cx).text().to_string();
                let rows = Self::command_palette_rows(&raw_q);
                let q_ent = query.clone();
                let list_el: AnyElement = if rows.is_empty() {
                    empty_state(
                        "No Matching Workspaces or Actions",
                        "Try searching for overview, packages, profiles, themes, snapshots, or installer.",
                        &t,
                    )
                    .into_any_element()
                } else {
                    div()
                        .id("cmd-pal-scroll")
                        .w_full()
                        .min_w_0()
                        .max_h(px(360.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .children(rows.into_iter().take(12).enumerate().map(
                            |(ix, (title, sub, act_id, target))| {
                                let is_first = ix == 0;
                                div()
                                    .id(gpui::SharedString::from(format!("pal-row-{}", act_id)))
                                    .w_full()
                                    .min_w_0()
                                    .flex_shrink_0()
                                    .px(px(10.0))
                                    .py(px(8.0))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(if is_first {
                                        t.primary_border
                                    } else {
                                        t.hairline
                                    })
                                    .bg(if is_first { t.primary_soft } else { t.inset_bg })
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.bg(t.primary_soft).border_color(t.primary_border)
                                    })
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.execute_palette_target(&target, cx);
                                    }))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(13.0))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(t.fg)
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(t.fg_muted)
                                                    .child(sub),
                                            )
                                            .when(is_first, |d| {
                                                d.child(
                                                    design_system::code_pill("Enter", &t)
                                                        .text_size(px(10.0)),
                                                )
                                            }),
                                    )
                            },
                        ))
                        .into_any_element()
                };
                let body = div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(q_ent)
                    .child(list_el)
                    .into_any_element();
                let footer = btn("pal-close", "Close (Esc)", BtnVariant::Secondary, false, &t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.active_modal = None;
                        cx.notify();
                    }))
                    .into_any_element();
                modal_shell(
                    "Command Palette",
                    Some("Ctrl+K · Press Enter to run the top match"),
                    560.0,
                    &t,
                    body,
                    footer,
                )
            }
            ModalState::PathPrompt {
                title,
                subtitle,
                is_save,
                input,
                target,
            } => {
                let inp_clone = input.clone();
                let tgt = *target;
                let body = div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(inp_clone.clone())
                    .into_any_element();
                let footer = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        btn("pp-cancel", "Cancel", BtnVariant::Secondary, false, &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.active_modal = None;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        btn(
                            "pp-ok",
                            if *is_save { "Save" } else { "Open" },
                            BtnVariant::Primary,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let raw = inp_clone.read(cx).text().trim().to_string();
                            this.active_modal = None;
                            if !raw.is_empty() {
                                this.handle_picked_path(tgt, PathBuf::from(raw), cx);
                            } else {
                                cx.notify();
                            }
                        })),
                    )
                    .into_any_element();
                modal_shell(
                    title.clone(),
                    Some(subtitle.as_str()),
                    540.0,
                    &t,
                    body,
                    footer,
                )
            }
        };

        let dismiss_on_backdrop = matches!(
            modal,
            ModalState::Info { .. } | ModalState::CommandPalette { .. }
        );

        Some(
            div()
                .id("modal-backdrop")
                .absolute()
                .inset_0()
                .bg(gpui::hsla(0.0, 0.0, 0.0, if t.is_light { 0.40 } else { 0.62 }))
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        if dismiss_on_backdrop {
                            this.close_active_modal(cx);
                        }
                    }),
                )
                .child(
                    card.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| {
                            cx.stop_propagation();
                        }),
                    ),
                )
                .into_any_element(),
        )
    }

    fn render_active_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.active_page.as_str() {
            "overview" => self.render_page_overview(window, cx),
            "lifecycle" => self.render_page_lifecycle(window, cx),
            "diagnostics" => self.render_page_diagnostics(window, cx),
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
        let status_strip = self.status_banner.as_ref().map(|(ok, msg)| {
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
                .child(
                    design_system::icon_btn("status-dismiss", "✕", &t).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.status_banner = None;
                            cx.notify();
                        }),
                    ),
                )
        });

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
                                            .child(page_body),
                                    ),
                            )
                            .when(self.console_visible, |d| d.child(self.render_console(cx))),
                    ),
            )
            .children(modal)
    }
}
