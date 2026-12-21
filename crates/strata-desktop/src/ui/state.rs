//! Shared GPUI UI state definitions, workspace navigation metadata, modal models,
//! and asynchronous message types for `StrataApp`.

use crate::doctor::DiagnosticsReport;
use crate::installer::PreflightReport;
use crate::json::JsonValue;
use crate::lifecycle::{ClosureBuildPreview, ManifestDiffReport, SystemStatusReport};
use crate::packages::{PackageSyncReport, PackageVerifyInfo};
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
    pub subtitle: &'static str,
    pub group: &'static str,
    pub icon_name: &'static str,
    pub keywords: &'static str,
}

pub const NAV_ITEMS: &[NavItem] = &[
    NavItem {
        id: "overview",
        title: "Overview",
        subtitle: "Status and pending changes",
        group: "Device",
        icon_name: "home",
        keywords: "status diff pending manifest summary telemetry services hardware",
    },
    NavItem {
        id: "lifecycle",
        title: "Updates",
        subtitle: "Build, switch, and roll back system versions",
        group: "Device",
        icon_name: "updates",
        keywords: "lifecycle rebuild switch boot flake generations rollback gc clean",
    },
    NavItem {
        id: "snapshots",
        title: "Snapshots",
        subtitle: "Checkpoints for files and system state",
        group: "Device",
        icon_name: "history",
        keywords: "btrfs checkpoint cow backup prune restore persist recovery",
    },
    NavItem {
        id: "diagnostics",
        title: "Diagnostics",
        subtitle: "System health and configuration checks",
        group: "Device",
        icon_name: "health",
        keywords: "doctor health audit drift fix home nix storage",
    },
    NavItem {
        id: "packages",
        title: "Apps",
        subtitle: "Declared software and software discovery",
        group: "Software",
        icon_name: "apps",
        keywords: "extraPackages software nix install add remove search verify import export",
    },
    NavItem {
        id: "profiles",
        title: "Usage & features",
        subtitle: "Choose how this computer is used",
        group: "Software",
        icon_name: "sliders",
        keywords: "desktop laptop gaming workstation server sched_ext performance validate",
    },
    NavItem {
        id: "themes",
        title: "Appearance",
        subtitle: "Colors, contrast, and style",
        group: "Software",
        icon_name: "palette",
        keywords: "palette dark light daylight wcag colors obsidian alabaster",
    },
    NavItem {
        id: "persistence",
        title: "Persistence",
        subtitle: "Keep files and settings across restarts",
        group: "Data & access",
        icon_name: "archive",
        keywords: "persist ephemeral tmpfs bind mount preset",
    },
    NavItem {
        id: "security",
        title: "Security",
        subtitle: "Device protection, access, and accounts",
        group: "Data & access",
        icon_name: "shield",
        keywords: "hardening firewall nftables openssh keys password yescrypt extraUsers",
    },
    NavItem {
        id: "settings",
        title: "Advanced settings",
        subtitle: "Hardware, storage, network, and performance",
        group: "Advanced",
        icon_name: "settings",
        keywords: "setup raw json manifest studio runtime env hardware network sqm qos performance scheduler shader cache gamemode",
    },
];

#[allow(dead_code)]
pub const NAV_GROUPS: &[&str] = &["Device", "Software", "Data & access", "Advanced"];

/// Legacy page id kept as an alias for callers that used the old "lifecycle" name.
pub fn canonical_page_id(page_id: &str) -> &str {
    match page_id {
        "updates" => "lifecycle",
        "installer" => "installer",
        other => other,
    }
}

pub fn nav_item_for(page_id: &str) -> Option<&'static NavItem> {
    let id = canonical_page_id(page_id);
    NAV_ITEMS.iter().find(|item| item.id == id)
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
}

#[derive(Clone, Debug)]
pub enum ConfirmAction {
    Tack(Box<crate::packages::TackPlan>),
    Project(crate::devenv::ProjectPlan),
    AllowDirenv(crate::devenv::DirenvAllowPlan),
    Flatpak(String, bool, Box<JsonValue>),
    SavePackages(Vec<String>, bool, Box<JsonValue>),
    RestoreManifestBackup,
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
    SwitchToServerProfile,
    ResetFeatureOverrides,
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

pub struct LifecycleState {
    pub boot_only: bool,
    pub clean_mode: usize,
    pub clean_keep: i64,
    pub clean_since: Entity<TextInput>,
    pub clean_optimise: bool,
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

pub struct PackagesState {
    pub inventory: std::collections::HashMap<String, String>,
    pub tab: usize,
    pub add_input: Entity<TextInput>,
    pub nix_search_input: Entity<TextInput>,
    pub filter_input: Entity<TextInput>,
    pub flatpak_input: Entity<TextInput>,
    pub(super) tack_filter: Entity<TextInput>,
    pub(super) tack: super::tack::Browser,
    pub sort_asc: bool,
    pub selected: HashSet<String>,
    pub verify_cache: HashMap<String, PackageVerifyInfo>,
    pub nixpkgs_pill: String,
    pub verify_seq: u64,
    pub verify_loading: bool,
    pub search_seq: u64,
    pub search_loading: bool,
    pub(super) detail: Option<super::software::StoreApp>,
    pub(super) detail_seq: u64,
    pub(super) installing: Option<String>,
    pub last_search_query: String,
    pub(super) last_search_hits: Vec<super::software::StoreApp>,
    pub last_search_error: Option<String>,
    pub(super) devenv_scan: crate::devenv::ProjectScan,
    pub(super) devenv_filter: Entity<TextInput>,
    pub devenv_loading: bool,
    pub saving_project_tools: bool,
    pub devenv_scan_seq: u64,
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
    pub feature_search: Entity<TextInput>,
    pub feature_filter: String,
    pub has_battery: bool,
    pub has_kvm: bool,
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
    pub job_simulation: bool,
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
    pub network: JsonValue,
    pub desktop_environment: String,
    pub profile: String,
    pub palette: String,
    pub gpus_cache: Vec<String>,
    pub prime_cache: Option<JsonValue>,
    pub preseed_imported: bool,
    pub selected_disk: Option<crate::installer::DiskIdentity>,
    pub mounts_cache: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_page_is_reachable_in_exactly_one_group() {
        let mut seen = HashSet::new();
        for item in NAV_ITEMS {
            assert!(NAV_GROUPS.contains(&item.group), "{}", item.id);
            assert!(seen.insert(item.id), "duplicate page {}", item.id);
            assert!(nav_item_for(item.id).is_some());
        }
        assert_eq!(seen.len(), NAV_ITEMS.len());
    }

    #[test]
    fn updates_alias_resolves_to_lifecycle_page_id() {
        assert_eq!(canonical_page_id("updates"), "lifecycle");
        assert_eq!(nav_item_for("updates").map(|i| i.id), Some("lifecycle"));
        assert!(nav_item_for("installer").is_none());
    }
}
