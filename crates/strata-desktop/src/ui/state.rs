//! Shared GPUI UI state definitions, workspace navigation metadata, modal models,
//! and asynchronous message types for `StrataApp`.

use crate::doctor::DiagnosticsReport;
use crate::installer::PreflightReport;
use crate::json::JsonValue;
use crate::lifecycle::{ClosureBuildPreview, ManifestDiffReport, SystemStatusReport};
use crate::nix_profiles::{NixProfilePackage, NixProfilesSnapshot};
use crate::packages::{PackageSearchHit, PackageSyncReport, PackageVerifyInfo};
use crate::ProgressEvent;
use gpui::Entity;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use super::text_input::TextInput;

#[derive(Clone, Copy)]
pub struct NavItem {
    pub id: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    pub icon_glyph: &'static str,
    pub keywords: &'static str,
}

pub const NAV_ITEMS: &[NavItem] = &[
    NavItem {
        id: "overview",
        title: "Overview",
        group: "SYSTEM",
        icon_glyph: "◉",
        keywords: "status diff pending manifest summary telemetry services hardware",
    },
    NavItem {
        id: "lifecycle",
        title: "Lifecycle",
        group: "SYSTEM",
        icon_glyph: "↻",
        keywords: "rebuild switch boot flake generations rollback gc clean",
    },
    NavItem {
        id: "diagnostics",
        title: "Diagnostics",
        group: "SYSTEM",
        icon_glyph: "⚑",
        keywords: "doctor health audit drift fix home nix profiles storage",
    },
    NavItem {
        id: "intelligence",
        title: "Intelligence",
        group: "SYSTEM",
        icon_glyph: "✦",
        keywords: "self-heal watch anomaly forecast smart thermal psi watchdog security audit",
    },
    NavItem {
        id: "packages",
        title: "Packages",
        group: "DECLARATIVE STATE",
        icon_glyph: "◫",
        keywords:
            "extraPackages software nix install add remove search verify bundle import export",
    },
    NavItem {
        id: "nix_profiles",
        title: "Nix Profiles",
        group: "DECLARATIVE STATE",
        icon_glyph: "☰",
        keywords: "nix profile generation closure package rollback upgrade store env",
    },
    NavItem {
        id: "persistence",
        title: "Persistence",
        group: "DECLARATIVE STATE",
        icon_glyph: "◈",
        keywords: "persist ephemeral tmpfs bind mount preset",
    },
    NavItem {
        id: "profiles",
        title: "Profiles & Features",
        group: "DECLARATIVE STATE",
        icon_glyph: "⊞",
        keywords: "desktop laptop gaming workstation server sched_ext performance validate",
    },
    NavItem {
        id: "display",
        title: "Display & Monitors",
        group: "ENVIRONMENT",
        icon_glyph: "▭",
        keywords: "wayland kwin resolution scale vrr rotation motion pipewire gpu",
    },
    NavItem {
        id: "themes",
        title: "Design Themes",
        group: "ENVIRONMENT",
        icon_glyph: "◐",
        keywords: "palette dark light daylight wcag colors obsidian alabaster",
    },
    NavItem {
        id: "security",
        title: "Security & SSH",
        group: "ENVIRONMENT",
        icon_glyph: "⛨",
        keywords: "hardening firewall nftables openssh keys password yescrypt extraUsers",
    },
    NavItem {
        id: "snapshots",
        title: "Btrfs Snapshots",
        group: "STORAGE & PROVISIONING",
        icon_glyph: "◷",
        keywords: "checkpoint cow backup prune restore persist recovery",
    },
    NavItem {
        id: "settings",
        title: "Configuration",
        group: "STORAGE & PROVISIONING",
        icon_glyph: "⚙",
        keywords: "setup raw json manifest studio runtime env hardware network sqm qos",
    },
    NavItem {
        id: "installer",
        title: "System Installer",
        group: "STORAGE & PROVISIONING",
        icon_glyph: "⬇",
        keywords: "install livecd disko luks format partition preseed repair",
    },
];

pub const NAV_GROUPS: &[&str] = &[
    "SYSTEM",
    "DECLARATIVE STATE",
    "ENVIRONMENT",
    "STORAGE & PROVISIONING",
];

#[derive(Clone, Copy)]
pub struct OriginSubTab {
    pub page_id: &'static str,
    pub label: &'static str,
}

#[derive(Clone, Copy)]
pub struct OriginPillar {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub icon_glyph: &'static str,
    pub default_page: &'static str,
    pub tabs: &'static [OriginSubTab],
}

/// The 5 focused pillars of the StrataOS Origin Control Center.
/// Consolidates all essential system operations into calm, progressive workspaces
/// while keeping every underlying tool immediately accessible.
pub const ORIGIN_PILLARS: &[OriginPillar] = &[
    OriginPillar {
        id: "home",
        title: "Home",
        subtitle: "System status & Origin posture",
        icon_glyph: "◉",
        default_page: "overview",
        tabs: &[OriginSubTab {
            page_id: "overview",
            label: "Overview",
        }],
    },
    OriginPillar {
        id: "system",
        title: "System",
        subtitle: "Updates, snapshots & health",
        icon_glyph: "↻",
        default_page: "lifecycle",
        tabs: &[
            OriginSubTab {
                page_id: "lifecycle",
                label: "Updates & Generations",
            },
            OriginSubTab {
                page_id: "snapshots",
                label: "Btrfs Snapshots",
            },
            OriginSubTab {
                page_id: "diagnostics",
                label: "Health Audit",
            },
        ],
    },
    OriginPillar {
        id: "software",
        title: "Software",
        subtitle: "Declared packages & profiles",
        icon_glyph: "◫",
        default_page: "packages",
        tabs: &[
            OriginSubTab {
                page_id: "packages",
                label: "Declared Apps",
            },
            OriginSubTab {
                page_id: "nix_profiles",
                label: "Nix Profiles",
            },
        ],
    },
    OriginPillar {
        id: "privacy",
        title: "Privacy & State",
        subtitle: "Security, network & /persist",
        icon_glyph: "⛨",
        default_page: "security",
        tabs: &[
            OriginSubTab {
                page_id: "security",
                label: "Security & SSH",
            },
            OriginSubTab {
                page_id: "persistence",
                label: "Persistence (/persist)",
            },
        ],
    },
    OriginPillar {
        id: "setup",
        title: "Appearance & Setup",
        subtitle: "Themes, display & manifest",
        icon_glyph: "◐",
        default_page: "themes",
        tabs: &[
            OriginSubTab {
                page_id: "themes",
                label: "Themes",
            },
            OriginSubTab {
                page_id: "display",
                label: "Display",
            },
            OriginSubTab {
                page_id: "profiles",
                label: "Profiles & Hardware",
            },
            OriginSubTab {
                page_id: "settings",
                label: "Manifest & Config",
            },
        ],
    },
];

pub fn origin_pillar_for_page(page_id: &str) -> Option<&'static OriginPillar> {
    ORIGIN_PILLARS
        .iter()
        .find(|p| p.tabs.iter().any(|t| t.page_id == page_id))
}

pub enum WorkerMsg {
    Progress(ProgressEvent),
    PreviewReady(ClosureBuildPreview),
    Finished { ok: bool, summary: String },
}

#[derive(Clone)]
pub struct ShellSnapshot {
    pub status: SystemStatusReport,
    pub diff: Result<ManifestDiffReport, String>,
    pub doc: JsonValue,
    pub pkg_sync: PackageSyncReport,
    pub history: Vec<crate::history::OperationRecord>,
}

#[derive(Clone, Debug)]
pub enum ConfirmAction {
    RestoreManifestBackup,
    ClearHistory,
    DirectRebuild {
        boot_only: bool,
    },
    RollbackSystem {
        generation: Option<u64>,
    },
    CleanSystem {
        mode: usize,
        keep_count: usize,
        since: String,
        optimise: bool,
    },
    AutoRemediateDrift,
    RemovePackages {
        packages: Vec<String>,
    },
    ClearAllPackages,
    UpgradeAllProfilePackages {
        name: String,
        path: PathBuf,
    },
    RemoveProfilePackage {
        name: String,
        path: PathBuf,
        element: String,
    },
    RollbackNixProfile {
        name: String,
        path: PathBuf,
        generation: Option<u64>,
    },
    WipeProfileHistory {
        name: String,
        path: PathBuf,
        older_than: Option<String>,
    },
    SwitchToServerProfile,
    ResetFeatureOverrides,
    ClearMonitors,
    SaveSecurityPolicy {
        spec: crate::state::SecurityPolicySpec,
    },
    RemoveExtraUser {
        username: String,
    },
    PruneSnapshots {
        keep: usize,
    },
    RestoreSnapshotPath {
        snapshot: String,
        rel_path: String,
    },
    RepairTarget {
        target_root: PathBuf,
    },
    ExecuteInstall {
        wiz: Box<crate::installer::InstallerWizardState>,
    },
    RebootSystem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathTarget {
    ImportProfilePreset,
    ExportProfilePreset,
    ImportPackages,
    ExportPackages,
    ImportManifest,
    ExportManifest,
    ImportPreseed,
    ExportPreseed,
}

pub enum ModalState {
    Confirm {
        title: String,
        message: String,
        detail: Option<String>,
        confirm_label: String,
        danger: bool,
        action: ConfirmAction,
    },
    Info {
        title: String,
        subtitle: String,
        body: String,
    },
    ClosurePreview {
        preview: ClosureBuildPreview,
        boot_only: bool,
    },
    CommandPalette {
        query: Entity<TextInput>,
    },
    PathPrompt {
        title: String,
        subtitle: String,
        is_save: bool,
        input: Entity<TextInput>,
        target: PathTarget,
    },
}

pub struct OverviewState {
    pub telemetry: Option<crate::telemetry::OverviewTelemetry>,
    pub telemetry_loading: bool,
    pub activity_filter: String,
}

impl Default for OverviewState {
    fn default() -> Self {
        Self {
            telemetry: None,
            telemetry_loading: false,
            activity_filter: "all".into(),
        }
    }
}

pub struct LifecycleState {
    pub boot_only: bool,
    pub commit_flake: bool,
    pub rebuild_after_flake: bool,
    pub clean_mode: usize,
    pub clean_keep: i64,
    pub clean_since: Entity<TextInput>,
    pub clean_optimise: bool,
    pub flake_inputs: Vec<crate::lifecycle::FlakeInputStatus>,
    pub nix_mount: Option<crate::hardware::MountUsage>,
    pub generations: Vec<crate::lifecycle::SystemGeneration>,
}

pub struct DiagnosticsState {
    pub filter: String,
    pub report: Option<DiagnosticsReport>,
    pub loading: bool,
}

impl Default for DiagnosticsState {
    fn default() -> Self {
        Self {
            filter: "all".into(),
            report: None,
            loading: false,
        }
    }
}

pub struct IntelligenceState {
    pub snapshot: Option<crate::intelligence::HealthSnapshot>,
    pub history: Vec<crate::intelligence::TelemetrySample>,
    pub events: Vec<crate::intelligence::HealthEvent>,
    pub decision_queue: crate::autonomy::DecisionQueue,
    pub runtime_audit: Option<crate::autonomy::RuntimeSecurityAudit>,
    pub resilience: Option<crate::resilience::ResilienceSnapshot>,
    pub incidents: Vec<crate::resilience::SecurityIncident>,
    pub activation_verify: Option<crate::resilience::ActivationVerifyReport>,
    pub event_filter: String,
    pub self_heal_enable: bool,
    pub self_heal_mode: String,
    pub interval_secs: i64,
    pub cooldown_secs: i64,
    pub max_retries_per_hour: i64,
    pub storage_intelligence: bool,
    pub security_integrity: bool,
    pub perf_adaptive: bool,
    pub thermal_guard_c: i64,
    pub network_watchdog: bool,
    pub orch_enable: bool,
    pub orch_bg_cpu: i64,
    pub orch_bg_io: i64,
    pub orch_bg_mem_high: i64,
    pub orch_int_mem_low: i64,
    pub orch_defer_bat: bool,
    pub orch_defer_psi: i64,
    pub sec_runtime_audit: bool,
    pub res_enable: bool,
    pub res_drift: bool,
    pub res_incidents: bool,
    pub res_hw_trends: bool,
    pub res_post_verify: bool,
    pub res_max_rpo: i64,
    pub res_min_snaps: i64,
    pub res_flap_thresh: i64,
    pub res_off_host_target: Option<String>,
}

impl Default for IntelligenceState {
    fn default() -> Self {
        Self {
            snapshot: None,
            history: Vec::new(),
            events: Vec::new(),
            decision_queue: crate::autonomy::DecisionQueue::default(),
            runtime_audit: None,
            resilience: None,
            incidents: Vec::new(),
            activation_verify: None,
            event_filter: "all".into(),
            self_heal_enable: true,
            self_heal_mode: "safe".into(),
            interval_secs: 60,
            cooldown_secs: 300,
            max_retries_per_hour: 3,
            storage_intelligence: true,
            security_integrity: true,
            perf_adaptive: false,
            thermal_guard_c: 85,
            network_watchdog: true,
            orch_enable: true,
            orch_bg_cpu: 25,
            orch_bg_io: 25,
            orch_bg_mem_high: 40,
            orch_int_mem_low: 20,
            orch_defer_bat: true,
            orch_defer_psi: 15,
            sec_runtime_audit: true,
            res_enable: true,
            res_drift: true,
            res_incidents: true,
            res_hw_trends: true,
            res_post_verify: true,
            res_max_rpo: 36,
            res_min_snaps: 1,
            res_flap_thresh: 3,
            res_off_host_target: None,
        }
    }
}

pub struct PackagesState {
    pub add_input: Entity<TextInput>,
    pub nix_search_input: Entity<TextInput>,
    pub filter_input: Entity<TextInput>,
    pub active_category: String,
    pub status_filter: String,
    pub sort_asc: bool,
    pub selected: HashSet<String>,
    pub verify_cache: HashMap<String, PackageVerifyInfo>,
    pub profile_pkgs_cache: Vec<(String, Vec<NixProfilePackage>)>,
    pub profile_scan_seq: u64,
    pub nixpkgs_pill: String,
    pub active_profile_name: String,
    pub active_profile_path: Option<PathBuf>,
    pub verify_seq: u64,
    pub verify_loading: bool,
    pub search_seq: u64,
    pub search_loading: bool,
    pub last_search_query: String,
    pub last_search_hits: Vec<PackageSearchHit>,
    pub last_search_error: Option<String>,
    pub show_profile_crossref: bool,
    pub show_builtins: bool,
    pub show_history: bool,
}

pub struct NixProfilesState {
    pub custom_path: Entity<TextInput>,
    pub pkg_add: Entity<TextInput>,
    pub pkg_filter: Entity<TextInput>,
    pub wipe_older: Entity<TextInput>,
    pub selected_profile_path: Option<PathBuf>,
    pub active_tab: usize, // 0 = Packages, 1 = History & Rollback, 2 = Closure Diffs
    pub compare_from_gen: Option<u64>,
    pub compare_to_gen: Option<u64>,
    pub snapshot: Option<NixProfilesSnapshot>,
    pub loading: bool,
    pub show_history: bool,
}

pub struct PersistenceState {
    pub preset: String,
    pub scope_system: bool,
    pub kind_file: bool,
    pub path_input: Entity<TextInput>,
    pub search_input: Entity<TextInput>,
    pub show_builtins: bool,
    pub mounted_paths: HashSet<String>,
    pub builtin_ledger: Option<JsonValue>,
}

pub struct ProfilesState {
    pub compare_target: Option<String>,
    pub feature_search: Entity<TextInput>,
    pub feature_filter: String,
    pub perf_tuning: bool,
    pub perf_scheduler: String,
    pub perf_shader_gib: i64,
    pub perf_nix_iso: bool,
    pub perf_gamemode: bool,
    pub perf_thermald: bool,
    pub perf_irq: bool,
    pub perf_oomd_pct: i64,
    pub show_history: bool,
    pub has_battery: bool,
    pub has_kvm: bool,
}

pub struct DisplayState {
    pub motion_profile: String,
    pub audio_profile: String,
    pub kde_connect: bool,
    pub night_light_enable: bool,
    pub night_light_temp: i64,
    pub out_input: Entity<TextInput>,
    pub mode_input: Entity<TextInput>,
    pub pos_input: Entity<TextInput>,
    pub scale_input: Entity<TextInput>,
    pub vrr: String,
    pub rotation: String,
    pub detected_outputs: Vec<crate::hardware::LiveDisplayOutput>,
}

pub struct SecurityState {
    pub hardening: String,
    pub firewall: bool,
    pub tcp_ports: Entity<TextInput>,
    pub udp_ports: Entity<TextInput>,
    pub apparmor: bool,
    pub usbguard: bool,
    pub fido2: bool,
    pub auditd: bool,
    pub ssh_enable: bool,
    pub ssh_port: i64,
    pub pw_auth: bool,
    pub new_key: Entity<TextInput>,
    pub extra_user: Entity<TextInput>,
    pub extra_wheel: bool,
    pub pw_user: Entity<TextInput>,
    pub pw1: Entity<TextInput>,
    pub pw2: Entity<TextInput>,
}

pub struct SnapshotsState {
    pub label: Entity<TextInput>,
    pub keep_count: i64,
    pub rec_enable: bool,
    pub rec_schedule: String,
    pub rec_retention: i64,
    pub rec_min_free: i64,
    pub rec_pre_rebuild: bool,
    pub rec_boot_health: bool,
    pub restore_snap: Entity<TextInput>,
    pub restore_path: Entity<TextInput>,
    pub list: Vec<crate::snapshot::SnapshotItem>,
    pub persist_mount: Option<crate::hardware::MountUsage>,
}

pub struct SettingsState {
    pub active_tab: usize,
    pub show_storage_sec: bool,
    pub show_gpu_sec: bool,
    pub show_net_sec: bool,
    pub hostname: Entity<TextInput>,
    pub username: Entity<TextInput>,
    pub timezone: Entity<TextInput>,
    pub locale: Entity<TextInput>,
    pub kb_layout: Entity<TextInput>,
    pub kb_variant: Entity<TextInput>,
    pub kb_options: Entity<TextInput>,
    pub profile: String,
    pub palette: String,
    pub disk: Entity<TextInput>,
    pub encryption: bool,
    pub smartd: bool,
    pub tpm2_unlock: bool,
    pub tmpfs_root: Entity<TextInput>,
    pub tmpfs_tmp: Entity<TextInput>,
    pub zram_pct: i64,
    pub zram_max: i64,
    pub btrfs_auto_balance: bool,
    pub kernel: String,
    pub virt: String,
    pub fwupd: bool,
    pub thunderbolt: bool,
    pub sensors: bool,
    pub battery_limit: i64,
    pub nvidia_open: bool,
    pub gpu_intel: bool,
    pub gpu_amd: bool,
    pub gpu_nvidia: bool,
    pub prime_intel: Entity<TextInput>,
    pub prime_amd: Entity<TextInput>,
    pub prime_nvidia: Entity<TextInput>,
    pub dns: String,
    pub dns_dot: String,
    pub dnssec: String,
    pub mdns: bool,
    pub mac_rand: bool,
    pub tailscale: bool,
    pub nts: bool,
    pub tcp_bbr: bool,
    pub mtu_probe: bool,
    pub sqm_en: bool,
    pub sqm_up: i64,
    pub sqm_down: i64,
    pub sqm_rtt: Entity<TextInput>,
    pub qos_en: bool,
    pub qos_dscp: String,
    pub qos_prio: i64,
    pub qos_ports: Entity<TextInput>,
    pub perf_tuning: bool,
    pub perf_sched: String,
    pub shader_max: i64,
    pub nix_daemon_iso: bool,
    pub gamemode: bool,
    pub thermald: bool,
    pub irqbalance: bool,
    pub oomd_limit: i64,
    pub raw_manifest: Entity<TextInput>,
}

pub struct InstallerState {
    pub edition: String,
    pub current_step: usize,
    pub loading: bool,
    pub preflight: Option<PreflightReport>,
    pub job_active: bool,
    pub job_started: Option<Instant>,
    pub job_elapsed_secs: Option<f64>,
    pub job_ok: Option<bool>,
    pub job_percent: usize,
    pub job_phase: String,
    pub job_detail: String,
    pub job_summary: String,
    pub job_log_lines: Vec<String>,
    pub show_tech_log: bool,
    pub show_advanced_target: bool,
    pub disk: Entity<TextInput>,
    pub target_root: Entity<TextInput>,
    pub encryption: bool,
    pub use_login_pw_luks: bool,
    pub luks_pw1: Entity<TextInput>,
    pub luks_pw2: Entity<TextInput>,
    pub hostname: Entity<TextInput>,
    pub username: Entity<TextInput>,
    pub pw1: Entity<TextInput>,
    pub pw2: Entity<TextInput>,
    pub pw_hash_cache: String,
    pub locale: Entity<TextInput>,
    pub keyboard: Entity<TextInput>,
    pub timezone: Entity<TextInput>,
    pub dns: String,
    pub profile: String,
    pub palette: String,
    pub gpus_cache: Vec<String>,
    pub prime_cache: Option<JsonValue>,
    pub preseed_imported: bool,
    pub mounts_cache: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_origin_pillars_cover_essential_workspaces() {
        assert_eq!(ORIGIN_PILLARS.len(), 5);
        for pillar in ORIGIN_PILLARS {
            assert!(!pillar.tabs.is_empty());
            assert!(
                NAV_ITEMS.iter().any(|n| n.id == pillar.default_page),
                "default_page '{}' must exist in NAV_ITEMS",
                pillar.default_page
            );
            for tab in pillar.tabs {
                assert!(
                    NAV_ITEMS.iter().any(|n| n.id == tab.page_id),
                    "tab '{}' must exist in NAV_ITEMS",
                    tab.page_id
                );
                assert_eq!(
                    origin_pillar_for_page(tab.page_id).map(|p| p.id),
                    Some(pillar.id)
                );
            }
        }
        assert_eq!(origin_pillar_for_page("overview").map(|p| p.id), Some("home"));
        assert_eq!(origin_pillar_for_page("snapshots").map(|p| p.id), Some("system"));
        assert_eq!(origin_pillar_for_page("persistence").map(|p| p.id), Some("privacy"));
        assert_eq!(origin_pillar_for_page("themes").map(|p| p.id), Some("setup"));
    }
}
