//! System Lifecycle Engine: Status, Manifest Diff, Single-Build Closure Preview & Activation,
//! Flake Input Updates, Generations & Rollback, Garbage Collection, and Persistent Passwords.

use crate::config::{AppConfig, Origin};
use crate::contract::reserved_usernames;
use crate::installer::hash_password;
use crate::json::JsonValue;
use crate::lock::{
    backup_flake_lock_direct, format_unix_timestamp_utc, is_permission_denied, is_root,
    is_writable_path, priv_helper_command, privileged_command, run_priv_op, sha256_hex,
    write_private_file_atomic, write_secret_file_direct, FileLock, FwupdRefreshSwitchGuard,
};
use crate::schema::{is_valid_username, normalize_to_v2, validate_manifest};
use crate::snapshot::list_snapshots;
use crate::state::{default_manifest_template, get_edition, load_manifest};
use crate::VERSION;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub use crate::ProgressEvent;

fn is_canonical_flake_dir(path: &Path) -> bool {
    path == Path::new("/persist/etc/nixos") || path == Path::new("/etc/nixos")
}

#[derive(Clone, Debug)]
pub struct SystemStatusReport {
    pub distro: String,
    pub edition: String,
    pub version: String,
    pub hostname: String,
    pub username: String,
    pub profile: String,
    pub palette: String,
    pub kernel_track: String,
    pub persistence_preset: String,
    pub current_generation: String,
    pub snapshot_count: usize,
    pub manifest_exists: bool,
    pub manifest_valid: bool,
    pub manifest_errors: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingState {
    Synced,
    RebuildNeeded,
    RebootRequired,
    NoBaseline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffSource {
    ActivatedGeneration,
    RecordedActivation,
    BackupFallback,
    None,
}

impl DiffSource {
    pub fn label(self) -> &'static str {
        match self {
            DiffSource::ActivatedGeneration => {
                "active generation (/etc/strata/activated-manifest.json)"
            }
            DiffSource::RecordedActivation => "last recorded Strata rebuild",
            DiffSource::BackupFallback => "backup snapshot (manifest.json.bak)",
            DiffSource::None => "no baseline",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DiffChange {
    pub key: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug)]
pub struct ManifestDiffReport {
    pub has_backup: bool,
    pub changed: bool,
    pub pending_state: PendingState,
    pub source: DiffSource,
    pub reason: String,
    pub changes: Vec<DiffChange>,
}

#[derive(Clone, Debug)]
pub struct ClosureBuildPreview {
    pub action: String,
    pub flake_ref: String,
    pub out_link: PathBuf,
    pub store_path: PathBuf,
    pub closure_diff: String,
    pub dry_run: bool,
}

#[derive(Clone, Debug)]
pub struct FlakeInputStatus {
    pub name: String,
    pub rev: String,
    pub short_rev: String,
    pub last_modified: u64,
    pub age_days: u64,
}

#[derive(Clone, Debug)]
pub struct FlakeInputChange {
    pub name: String,
    pub before_rev: String,
    pub after_rev: String,
}

#[derive(Clone, Debug)]
pub struct FlakeUpdateReport {
    pub changes: Vec<FlakeInputChange>,
    pub committed: bool,
    pub rebuilt: bool,
    pub dry_run: bool,
    pub summary: String,
}

#[derive(Clone, Debug)]
pub struct SystemGeneration {
    pub generation: u64,
    pub store_path: String,
    pub current: bool,
    pub created_utc: String,
    pub nixos_label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CleanRetention {
    KeepCount(usize),
    KeepSince(String),
}

pub fn get_system_status(cfg: &AppConfig) -> SystemStatusReport {
    let manifest_exists = cfg.manifest_path.value.exists();
    let doc_res = load_manifest(&cfg.manifest_path.value);
    let (manifest_valid, manifest_errors) = match &doc_res {
        Ok(d) => match validate_manifest(d) {
            Ok(()) => (true, Vec::new()),
            Err(e) => (false, e),
        },
        Err(e) => (false, vec![e.clone()]),
    };

    let doc_ok = doc_res.as_ref().ok();
    let str_or = |key: &str, def: &str| -> String {
        doc_ok
            .and_then(|d| d.get(key).and_then(|v| v.as_str()))
            .unwrap_or(def)
            .to_string()
    };

    let edition = doc_ok
        .map(get_edition)
        .unwrap_or_else(|| get_edition(&JsonValue::Object(Vec::new())));
    let is_origin = edition == "origin";
    let default_pal = if is_origin {
        "origin-stone"
    } else {
        "obsidian-cyan"
    };
    let default_persist = if is_origin { "minimal" } else { "workstation" };

    let palette = doc_ok
        .and_then(|d| d.get_path(&["theme", "palette"]).and_then(|v| v.as_str()))
        .unwrap_or(default_pal)
        .to_string();
    let kernel_track = doc_ok
        .and_then(|d| d.get_path(&["hardware", "kernel"]).and_then(|v| v.as_str()))
        .unwrap_or("latest")
        .to_string();
    let persistence_preset = doc_ok
        .and_then(|d| {
            d.get_path(&["persistence", "preset"])
                .and_then(|v| v.as_str())
        })
        .unwrap_or(default_persist)
        .to_string();

    let snaps = list_snapshots(cfg);
    let current_generation = fs::read_link("/nix/var/nix/profiles/system")
        .ok()
        .and_then(|pb| {
            pb.file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "unavailable".into());

    SystemStatusReport {
        distro: if is_origin {
            "StrataOS Origin".into()
        } else {
            "StrataOS".into()
        },
        edition,
        version: VERSION.into(),
        hostname: str_or("hostname", if is_origin { "strata-origin" } else { "strata" }),
        username: str_or("username", "user"),
        profile: str_or("profile", "desktop"),
        palette,
        kernel_track,
        persistence_preset,
        current_generation,
        snapshot_count: snaps.len(),
        manifest_exists,
        manifest_valid,
        manifest_errors,
    }
}

fn deep_merge_json(base: &mut JsonValue, overlay: &JsonValue) {
    if let (Some(_), Some(ov_entries)) = (base.as_object(), overlay.as_object()) {
        for (k, ov_val) in ov_entries {
            if ov_val.is_object() {
                if let Some(existing) = base.get_mut(k) {
                    if existing.is_object() {
                        deep_merge_json(existing, ov_val);
                        continue;
                    }
                }
            }
            base.set(k, ov_val.clone());
        }
    } else {
        *base = overlay.clone();
    }
}

/// Normalizes a Schema v2 manifest (and applies NixOS `modules/options.nix` defaults)
/// so cosmetic formatting, key ordering, transient installer fields, and omitted defaults
/// never produce false-positive pending diffs.
pub(crate) fn canonicalize_manifest_for_diff(doc: &JsonValue) -> JsonValue {
    let mut normalized = normalize_to_v2(doc);
    for transient in [
        "password",
        "passwordHash",
        "luksPassword",
        "confirmDisk",
        "stateless",
    ] {
        normalized.remove(transient);
    }
    if let Some(desktop) = normalized.get_mut("desktop") {
        desktop.remove("enable");
    }
    if let Some(storage) = normalized.get_mut("storage") {
        storage.remove("luksKeyFile");
    }

    let profile = normalized
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop")
        .to_string();
    let gaming_feat = normalized
        .get_path(&["features", "gaming"])
        .and_then(|v| v.as_bool())
        .unwrap_or(profile == "gaming");
    let printing_feat = normalized
        .get_path(&["features", "printing"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let scanning_feat = normalized
        .get_path(&["features", "scanning"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let hardening = normalized
        .get_path(&["security", "hardening"])
        .and_then(|v| v.as_str())
        .unwrap_or("standard");
    let mut base = default_manifest_template();
    base.set_path(
        &["features", "gaming"],
        JsonValue::Bool(profile == "gaming"),
    );
    base.set_path(
        &["desktop", "audioProfile"],
        JsonValue::String(
            if profile == "gaming" || profile == "workstation" {
                "low-latency"
            } else {
                "balanced"
            }
            .into(),
        ),
    );
    base.set_path(
        &["hardware", "thunderbolt"],
        JsonValue::Bool(profile == "laptop" || profile == "workstation"),
    );
    base.set_path(
        &["hardware", "sensors"],
        JsonValue::Bool(profile == "laptop"),
    );
    base.set_path(
        &["security", "apparmor"],
        JsonValue::Bool(hardening == "strict"),
    );
    base.set_path(
        &["security", "auditd"],
        JsonValue::Bool(hardening == "strict"),
    );
    base.set_path(&["network", "nts"], JsonValue::Bool(hardening == "strict"));
    base.set_path(
        &["network", "mdns"],
        JsonValue::Bool(printing_feat || scanning_feat),
    );
    base.set_path(
        &["network", "macRandomization"],
        JsonValue::Bool(profile == "laptop" || profile == "powersave"),
    );
    base.set_path(
        &["performance", "tuning"],
        JsonValue::Bool(profile != "powersave"),
    );
    base.set_path(
        &["performance", "nixDaemonIsolation"],
        JsonValue::Bool(profile != "server"),
    );
    base.set_path(
        &["performance", "gamemode"],
        JsonValue::Bool(gaming_feat || profile == "gaming"),
    );
    base.set_path(
        &["performance", "thermald"],
        JsonValue::Bool(profile == "laptop" || profile == "powersave"),
    );
    base.set_path(
        &["performance", "irqbalance"],
        JsonValue::Bool(profile == "workstation" || profile == "server"),
    );
    base.set_path(
        &["performance", "adaptive"],
        JsonValue::Bool(profile == "laptop" || profile == "workstation"),
    );
    deep_merge_json(&mut base, &normalized);

    if let Some(monitors) = base
        .get_path(&["desktop", "monitors"])
        .and_then(|v| v.as_array())
        .cloned()
    {
        let norm_monitors: Vec<JsonValue> = monitors
            .into_iter()
            .map(|mut m| {
                if m.is_object() {
                    for (k, def) in [
                        ("mode", "preferred"),
                        ("position", "auto"),
                        ("scale", "1"),
                        ("vrr", "automatic"),
                        ("rotation", "normal"),
                    ] {
                        if m.get(k).is_none() {
                            m.set(k, JsonValue::String(def.into()));
                        }
                    }
                }
                m
            })
            .collect();
        base.set_path(&["desktop", "monitors"], JsonValue::Array(norm_monitors));
    }

    if let Some(users) = base.get("extraUsers").and_then(|v| v.as_array()).cloned() {
        let norm_users: Vec<JsonValue> = users
            .into_iter()
            .map(|mut u| {
                if u.is_object() {
                    if u.get("wheel").is_none() {
                        u.set("wheel", JsonValue::Bool(false));
                    }
                    if u.get("authorizedKeys").is_none() {
                        u.set("authorizedKeys", JsonValue::Array(Vec::new()));
                    }
                }
                u
            })
            .collect();
        base.set("extraUsers", JsonValue::Array(norm_users));
    }

    base
}

fn json_semantically_eq(a: &JsonValue, b: &JsonValue) -> bool {
    match (a, b) {
        (JsonValue::Null, JsonValue::Null) => true,
        (JsonValue::Bool(x), JsonValue::Bool(y)) => x == y,
        (JsonValue::Number(x), JsonValue::Number(y)) => (x - y).abs() < 1e-9,
        (JsonValue::String(x), JsonValue::String(y)) => x == y,
        (JsonValue::Array(xs), JsonValue::Array(ys)) => {
            xs.len() == ys.len()
                && xs
                    .iter()
                    .zip(ys.iter())
                    .all(|(x, y)| json_semantically_eq(x, y))
        }
        (JsonValue::Object(ao), JsonValue::Object(bo)) => {
            let amap: BTreeMap<&str, &JsonValue> =
                ao.iter().map(|(k, v)| (k.as_str(), v)).collect();
            let bmap: BTreeMap<&str, &JsonValue> =
                bo.iter().map(|(k, v)| (k.as_str(), v)).collect();
            amap.len() == bmap.len()
                && amap
                    .iter()
                    .all(|(k, av)| bmap.get(k).is_some_and(|bv| json_semantically_eq(av, bv)))
        }
        _ => false,
    }
}

fn diff_json_trees(prefix: &str, before: &JsonValue, after: &JsonValue, out: &mut Vec<DiffChange>) {
    if json_semantically_eq(before, after) {
        return;
    }
    if let (Some(b_entries), Some(a_entries)) = (before.as_object(), after.as_object()) {
        let mut keys: Vec<&str> = b_entries
            .iter()
            .map(|(k, _)| k.as_str())
            .chain(a_entries.iter().map(|(k, _)| k.as_str()))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        for k in keys {
            let child_key = if prefix.is_empty() {
                k.to_string()
            } else {
                format!("{}.{}", prefix, k)
            };
            match (before.get(k), after.get(k)) {
                (Some(bv), Some(av)) => diff_json_trees(&child_key, bv, av, out),
                (None, Some(av)) => out.push(DiffChange {
                    key: child_key,
                    before: "(unset)".into(),
                    after: av.to_string_compact(),
                }),
                (Some(bv), None) => out.push(DiffChange {
                    key: child_key,
                    before: bv.to_string_compact(),
                    after: "(removed)".into(),
                }),
                (None, None) => {}
            }
        }
    } else {
        out.push(DiffChange {
            key: prefix.to_string(),
            before: before.to_string_compact(),
            after: after.to_string_compact(),
        });
    }
}

fn diff_canonical_docs(before: &JsonValue, after: &JsonValue) -> Vec<DiffChange> {
    let mut changes = Vec::new();
    diff_json_trees("", before, after, &mut changes);
    changes
}

fn is_system_manifest_path(cfg: &AppConfig) -> bool {
    cfg.manifest_path.origin == Origin::Default
        || matches!(
            cfg.manifest_path.value.to_str(),
            Some(
                "/persist/etc/nixos/manifest.json"
                    | "/etc/nixos/manifest.json"
                    | "/etc/strata/flake/manifest.json"
            )
        )
}

fn activation_state_path() -> Option<PathBuf> {
    if let Ok(explicit) = env::var("STRATA_ACTIVATION_STATE") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    if let Ok(xdg) = env::var("XDG_STATE_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("strata/activation-state.json"));
        }
    }
    env::var("HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|home| PathBuf::from(home).join(".local/state/strata/activation-state.json"))
}

pub(crate) fn record_activation_success_at(
    cfg: &AppConfig,
    action: &str,
    state_path: Option<&Path>,
) {
    if cfg.dry_run.value {
        return;
    }
    let Some(path) = state_path else {
        return;
    };
    let Ok(bytes) = fs::read(&cfg.manifest_path.value) else {
        return;
    };
    let Ok(raw_str) = std::str::from_utf8(&bytes) else {
        return;
    };
    let Ok(doc) = JsonValue::parse(raw_str) else {
        return;
    };
    let sha = sha256_hex(&bytes);
    let profile_dir = env::var("STRATA_SYSTEM_PROFILE_DIR")
        .unwrap_or_else(|_| "/nix/var/nix/profiles".to_string());
    let generation = fs::read_link(Path::new(&profile_dir).join("system"))
        .ok()
        .and_then(|pb| {
            pb.file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "unavailable".into());

    let mut root = fs::read_to_string(path)
        .ok()
        .and_then(|s| JsonValue::parse(&s).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| JsonValue::Object(Vec::new()));

    let key = cfg.manifest_path.value.display().to_string();
    let entry = JsonValue::Object(vec![
        ("manifestPath".into(), JsonValue::String(key.clone())),
        ("manifestSha256".into(), JsonValue::String(sha)),
        ("action".into(), JsonValue::String(action.to_string())),
        ("generation".into(), JsonValue::String(generation)),
        ("manifest".into(), doc),
    ]);
    root.set(&key, entry);
    let payload = format!("{}\n", root.to_string_pretty());
    let _ = write_private_file_atomic(path, payload.as_bytes());
}

fn record_activation_success(cfg: &AppConfig, action: &str) {
    let path = activation_state_path();
    record_activation_success_at(cfg, action, path.as_deref());
}

pub(crate) fn clear_activation_record_at(cfg: &AppConfig, state_path: Option<&Path>) {
    let Some(path) = state_path else {
        return;
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(mut root) = JsonValue::parse(&raw) else {
        return;
    };
    let key = cfg.manifest_path.value.display().to_string();
    if root.remove(&key).is_some() {
        let payload = format!("{}\n", root.to_string_pretty());
        let _ = write_private_file_atomic(path, payload.as_bytes());
    }
}

fn clear_activation_record(cfg: &AppConfig) {
    let path = activation_state_path();
    clear_activation_record_at(cfg, path.as_deref());
}

fn activated_manifest_path(cfg: &AppConfig) -> Option<PathBuf> {
    let sys_manifest = is_system_manifest_path(cfg);
    env::var("STRATA_ACTIVATED_MANIFEST")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| sys_manifest.then(|| PathBuf::from("/etc/strata/activated-manifest.json")))
}

/// Loads the currently active baseline manifest for comparison against desired `manifest.json`
/// without falling back to `.bak` edits (returns `None` if no generation or rebuild baseline exists).
pub fn load_active_baseline_manifest(cfg: &AppConfig) -> Option<(JsonValue, DiffSource)> {
    if let Some(act_p) = activated_manifest_path(cfg) {
        if act_p.exists() {
            if let Ok(doc) = load_manifest(&act_p) {
                return Some((doc, DiffSource::ActivatedGeneration));
            }
        }
    }
    if let Some(st_p) = activation_state_path() {
        if st_p.exists() {
            if let Ok(state_doc) = load_manifest(&st_p) {
                let key = cfg.manifest_path.value.display().to_string();
                if let Some(doc) = state_doc
                    .get(&key)
                    .and_then(|e| e.get("manifest"))
                    .filter(|m| m.is_object())
                {
                    return Some((doc.clone(), DiffSource::RecordedActivation));
                }
            }
        }
    }
    None
}

pub fn get_manifest_diff(cfg: &AppConfig) -> Result<ManifestDiffReport, String> {
    let sys_manifest = is_system_manifest_path(cfg);
    let activated_path = activated_manifest_path(cfg);
    let staged_path = env::var("STRATA_STAGED_MANIFEST")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            sys_manifest.then(|| {
                let profile_dir = env::var("STRATA_SYSTEM_PROFILE_DIR")
                    .unwrap_or_else(|_| "/nix/var/nix/profiles".to_string());
                PathBuf::from(profile_dir).join("system/etc/strata/activated-manifest.json")
            })
        });
    let state_path = activation_state_path();
    get_manifest_diff_with_paths(
        cfg,
        activated_path.as_deref(),
        staged_path.as_deref(),
        state_path.as_deref(),
    )
}

pub(crate) fn get_manifest_diff_with_paths(
    cfg: &AppConfig,
    activated_path: Option<&Path>,
    staged_path: Option<&Path>,
    state_path: Option<&Path>,
) -> Result<ManifestDiffReport, String> {
    let cur_bytes = fs::read(&cfg.manifest_path.value).map_err(|e| {
        format!(
            "failed to read {}: {}",
            cfg.manifest_path.value.display(),
            e
        )
    })?;
    let cur_raw = std::str::from_utf8(&cur_bytes).map_err(|e| {
        format!(
            "invalid UTF-8 in {}: {}",
            cfg.manifest_path.value.display(),
            e
        )
    })?;
    let cur_doc = JsonValue::parse(cur_raw).map_err(|e| {
        format!(
            "invalid JSON in {}: {}",
            cfg.manifest_path.value.display(),
            e
        )
    })?;
    let cur_canon = canonicalize_manifest_for_diff(&cur_doc);
    let cur_sha = sha256_hex(&cur_bytes);
    let bak_path = cfg.manifest_path.value.with_extension("json.bak");
    let has_backup = bak_path.exists();

    // Priority 1: Authoritative NixOS active generation manifest (`/etc/strata/activated-manifest.json`)
    if let Some(act_p) = activated_path {
        if act_p.exists() {
            if let Ok(act_doc) = load_manifest(act_p) {
                let act_canon = canonicalize_manifest_for_diff(&act_doc);
                let changes = diff_canonical_docs(&act_canon, &cur_canon);
                if changes.is_empty() {
                    return Ok(ManifestDiffReport {
                        has_backup,
                        changed: false,
                        pending_state: PendingState::Synced,
                        source: DiffSource::ActivatedGeneration,
                        reason:
                            "Desired manifest.json matches the currently active NixOS generation."
                                .into(),
                        changes,
                    });
                }

                if let Some(stg_p) = staged_path {
                    if stg_p.exists() {
                        if let Ok(stg_doc) = load_manifest(stg_p) {
                            let stg_canon = canonicalize_manifest_for_diff(&stg_doc);
                            if json_semantically_eq(&stg_canon, &cur_canon) {
                                return Ok(ManifestDiffReport {
                                    has_backup,
                                    changed: true,
                                    pending_state: PendingState::RebootRequired,
                                    source: DiffSource::ActivatedGeneration,
                                    reason: "Changes are built and staged for next boot (--boot). Reboot or run Switch in Lifecycle to activate now."
                                        .into(),
                                    changes,
                                });
                            }
                        }
                    }
                }

                return Ok(ManifestDiffReport {
                    has_backup,
                    changed: true,
                    pending_state: PendingState::RebuildNeeded,
                    source: DiffSource::ActivatedGeneration,
                    reason: format!(
                        "{} setting(s) in manifest.json differ from the active NixOS generation. Run Build & Switch in Lifecycle to apply.",
                        changes.len()
                    ),
                    changes,
                });
            }
        }
    }

    // Priority 2: User-local recorded activation state from completed StrataOS rebuilds
    if let Some(st_p) = state_path {
        if st_p.exists() {
            if let Ok(state_doc) = load_manifest(st_p) {
                let key = cfg.manifest_path.value.display().to_string();
                if let Some(entry) = state_doc.get(&key) {
                    let rec_sha = entry
                        .get("manifestSha256")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let rec_action = entry
                        .get("action")
                        .and_then(|v| v.as_str())
                        .unwrap_or("switch");
                    let rec_canon = entry.get("manifest").map(canonicalize_manifest_for_diff);
                    let matches = rec_sha == cur_sha
                        || rec_canon
                            .as_ref()
                            .is_some_and(|rc| json_semantically_eq(rc, &cur_canon));

                    if matches {
                        if rec_action == "boot" {
                            return Ok(ManifestDiffReport {
                                has_backup,
                                changed: true,
                                pending_state: PendingState::RebootRequired,
                                source: DiffSource::RecordedActivation,
                                reason: "Last rebuild staged changes for next boot (--boot). Reboot or run Switch in Lifecycle to activate now."
                                    .into(),
                                changes: Vec::new(),
                            });
                        }
                        return Ok(ManifestDiffReport {
                            has_backup,
                            changed: false,
                            pending_state: PendingState::Synced,
                            source: DiffSource::RecordedActivation,
                            reason:
                                "Desired manifest.json matches the last completed StrataOS rebuild."
                                    .into(),
                            changes: Vec::new(),
                        });
                    }

                    if let Some(rc) = rec_canon {
                        let changes = diff_canonical_docs(&rc, &cur_canon);
                        return Ok(ManifestDiffReport {
                            has_backup,
                            changed: !changes.is_empty(),
                            pending_state: if changes.is_empty() {
                                PendingState::Synced
                            } else {
                                PendingState::RebuildNeeded
                            },
                            source: DiffSource::RecordedActivation,
                            reason: if changes.is_empty() {
                                "Desired manifest.json matches the last completed StrataOS rebuild."
                                    .into()
                            } else {
                                format!(
                                    "{} setting(s) edited since the last recorded rebuild. Run Build & Switch in Lifecycle to apply.",
                                    changes.len()
                                )
                            },
                            changes,
                        });
                    }
                }
            }
        }
    }

    // Priority 3: Backup fallback (`manifest.json.bak`) when no generation snapshot or activation record exists
    if !has_backup {
        return Ok(ManifestDiffReport {
            has_backup: false,
            changed: false,
            pending_state: PendingState::NoBaseline,
            source: DiffSource::None,
            reason: "No active generation manifest (/etc/strata/activated-manifest.json), recorded rebuild, or .bak snapshot yet."
                .into(),
            changes: Vec::new(),
        });
    }

    let bak_doc = load_manifest(&bak_path)?;
    let bak_canon = canonicalize_manifest_for_diff(&bak_doc);
    let changes = diff_canonical_docs(&bak_canon, &cur_canon);
    if changes.is_empty() {
        Ok(ManifestDiffReport {
            has_backup: true,
            changed: false,
            pending_state: PendingState::Synced,
            source: DiffSource::BackupFallback,
            reason: "Working manifest.json matches manifest.json.bak.".into(),
            changes,
        })
    } else {
        Ok(ManifestDiffReport {
            has_backup: true,
            changed: true,
            pending_state: PendingState::RebuildNeeded,
            source: DiffSource::BackupFallback,
            reason: format!(
                "{} setting(s) differ from manifest.json.bak (active generation does not yet export /etc/strata/activated-manifest.json). Rebuild in Lifecycle to apply and synchronize state.",
                changes.len()
            ),
            changes,
        })
    }
}

pub fn run_streaming_command(
    cmd: &mut Command,
    phase: &str,
    base_pct: usize,
    max_pct: usize,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<Vec<String>, (String, Vec<String>)> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| (format!("failed to spawn {}: {}", phase, e), Vec::new()))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = std::sync::mpsc::channel::<String>();

    if let Some(out) = stdout {
        let tx_out = tx.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                if tx_out.send(line).is_err() {
                    break;
                }
            }
        });
    }
    if let Some(err) = stderr {
        let tx_err = tx.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(err);
            for line in reader.lines().map_while(Result::ok) {
                if tx_err.send(line).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);

    let mut recent: Vec<String> = Vec::new();
    let mut line_count = 0usize;
    let start = Instant::now();
    let mut last_emit = Instant::now();
    let mut exit_status: Option<std::process::ExitStatus> = None;
    let mut exited_at: Option<Instant> = None;

    let push_line = |raw_line: String,
                     recent: &mut Vec<String>,
                     line_count: &mut usize,
                     last_emit: &mut Instant,
                     emit: &mut dyn FnMut(ProgressEvent)| {
        let Some(parsed) = strata_core::nix_log::parse_nix_log_line(&raw_line) else {
            return;
        };
        let line = strata_core::nix_log::format_nix_log_event(&parsed);
        *line_count += 1;
        if recent.len() >= 60 {
            recent.remove(0);
        }
        recent.push(line.clone());

        let span = max_pct.saturating_sub(base_pct);
        let pct = base_pct + ((*line_count * span) / (*line_count + 120).max(1)).min(span);
        let detail = if line.trim().is_empty() {
            format!("Running {} ({}s)", phase, start.elapsed().as_secs())
        } else {
            line.trim().chars().take(120).collect()
        };
        *last_emit = Instant::now();
        emit(ProgressEvent {
            percent: pct,
            phase: phase.to_string(),
            detail,
            log_line: Some(line),
        });
    };

    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => push_line(
                line,
                &mut recent,
                &mut line_count,
                &mut last_emit,
                on_progress,
            ),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if exit_status.is_none() {
                    if let Ok(Some(st)) = child.try_wait() {
                        exit_status = Some(st);
                        exited_at = Some(Instant::now());
                    }
                }
                if let Some(ex_at) = exited_at {
                    if ex_at.elapsed() >= Duration::from_millis(400) {
                        while let Ok(line) = rx.try_recv() {
                            push_line(
                                line,
                                &mut recent,
                                &mut line_count,
                                &mut last_emit,
                                on_progress,
                            );
                        }
                        break;
                    }
                } else if last_emit.elapsed() >= Duration::from_secs(2) {
                    let span = max_pct.saturating_sub(base_pct);
                    let pct =
                        base_pct + ((line_count * span) / (line_count + 120).max(1)).min(span);
                    last_emit = Instant::now();
                    on_progress(ProgressEvent {
                        percent: pct,
                        phase: phase.to_string(),
                        detail: format!(
                            "Working on {} ({}s elapsed)...",
                            phase,
                            start.elapsed().as_secs()
                        ),
                        log_line: None,
                    });
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let status = match exit_status {
        Some(st) => st,
        None => child.wait().map_err(|e| {
            (
                format!("failed waiting for {}: {}", phase, e),
                recent.clone(),
            )
        })?,
    };
    if status.success() {
        on_progress(ProgressEvent {
            percent: max_pct,
            phase: phase.to_string(),
            detail: format!("Completed in {:.1}s", start.elapsed().as_secs_f64()),
            log_line: None,
        });
        Ok(recent)
    } else {
        Err((
            format!(
                "{} exited with status code {}",
                phase,
                status.code().unwrap_or(1)
            ),
            recent,
        ))
    }
}

pub fn build_and_preview_closure(
    cfg: &AppConfig,
    boot_only: bool,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<ClosureBuildPreview, String> {
    let doc = load_manifest(&cfg.manifest_path.value)?;
    if let Err(errs) = validate_manifest(&doc) {
        return Err(format!(
            "Manifest validation failed before build:\n  - {}",
            errs.join("\n  - ")
        ));
    }

    let action = if boot_only { "boot" } else { "switch" }.to_string();
    let flake_ref = format!("path:{}#strata", cfg.flake_dir.value.display());

    if cfg.dry_run.value {
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: format!(
                "Validated manifest and simulated {} for {}",
                action, flake_ref
            ),
            log_line: Some(format!(
                "[Simulation Mode] Would build {} and activate ({})",
                flake_ref, action
            )),
        });
        return Ok(ClosureBuildPreview {
            action,
            flake_ref,
            out_link: PathBuf::new(),
            store_path: PathBuf::new(),
            closure_diff:
                "[Simulation Mode] Manifest validated against Schema v2. Real Nix build skipped."
                    .into(),
            dry_run: true,
        });
    }

    let _lock = FileLock::acquire(&cfg.lock_file.value, true)?;

    let build_base = env::var("XDG_RUNTIME_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|s| PathBuf::from(s).join("strata-builds"))
        .unwrap_or_else(|| env::temp_dir().join(format!("strata-builds-{}", std::process::id())));
    fs::create_dir_all(&build_base)
        .map_err(|e| format!("failed to prepare private build link directory: {}", e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&build_base, fs::Permissions::from_mode(0o700));
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let out_link = build_base.join(format!("system-{}-{}", std::process::id(), nonce));
    let _ = fs::remove_file(&out_link);
    let build_attr = format!(
        "path:{}#nixosConfigurations.strata.config.system.build.toplevel",
        cfg.flake_dir.value.display()
    );

    on_progress(ProgressEvent {
        percent: 10,
        phase: "Nix Build".into(),
        detail: format!("Evaluating & building {}", build_attr),
        log_line: Some(format!(":: Building system closure {}", build_attr)),
    });

    let mut build_cmd = Command::new("nix");
    build_cmd
        .args([
            "--extra-experimental-features",
            "nix-command flakes",
            "--log-format",
            "internal-json",
            "build",
            &build_attr,
            "--out-link",
        ])
        .arg(&out_link);
    run_streaming_command(&mut build_cmd, "Nix Build", 15, 80, on_progress).map_err(
        |(err, recent)| {
            if recent.is_empty() {
                err
            } else {
                format!("{}\n\nRecent build output:\n{}", err, recent.join("\n"))
            }
        },
    )?;

    let raw_target = fs::read_link(&out_link).map_err(|e| {
        format!(
            "failed to resolve built closure symlink {}: {}",
            out_link.display(),
            e
        )
    })?;
    let store_path = fs::canonicalize(&raw_target).map_err(|e| {
        format!(
            "failed to canonicalize built closure {}: {}",
            raw_target.display(),
            e
        )
    })?;
    if !store_path.starts_with("/nix/store/") {
        let _ = fs::remove_file(&out_link);
        return Err(format!(
            "refusing non-store build output '{}': expected path under /nix/store/",
            store_path.display()
        ));
    }
    let closure_diff = if Path::new("/run/current-system").exists() {
        on_progress(ProgressEvent {
            percent: 90,
            phase: "Closure Diff".into(),
            detail: "Comparing /run/current-system against candidate build".into(),
            log_line: Some(":: Computing nix store diff-closures".into()),
        });
        let diff_out = Command::new("nix")
            .args([
                "--extra-experimental-features",
                "nix-command flakes",
                "store",
                "diff-closures",
                "/run/current-system",
            ])
            .arg(&out_link)
            .output();
        match diff_out {
            Ok(out) => {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if s.is_empty() {
                    "(no package version changes between /run/current-system and candidate)".into()
                } else {
                    s
                }
            }
            Err(e) => format!("(could not run nix store diff-closures: {})", e),
        }
    } else {
        format!(
            "Built system store path: {}\n(/run/current-system not present on this host for diff comparison)",
            store_path.display()
        )
    };

    on_progress(ProgressEvent {
        percent: 100,
        phase: "Preview Ready".into(),
        detail: "System closure built and awaiting activation confirmation".into(),
        log_line: None,
    });

    Ok(ClosureBuildPreview {
        action,
        flake_ref,
        out_link,
        store_path,
        closure_diff,
        dry_run: false,
    })
}

pub fn cancel_closure_preview(preview: &ClosureBuildPreview) {
    if !preview.out_link.as_os_str().is_empty() {
        let _ = fs::remove_file(&preview.out_link);
    }
}

fn maybe_create_pre_rebuild_snapshot(cfg: &AppConfig, on_progress: &mut dyn FnMut(ProgressEvent)) {
    if cfg.dry_run.value || !cfg.persist_root.value.exists() {
        return;
    }
    let enabled = load_manifest(&cfg.manifest_path.value)
        .ok()
        .and_then(|doc| {
            doc.get_path(&["recovery", "preRebuildSnapshot"])
                .and_then(|v| v.as_bool())
        })
        .unwrap_or(true);
    if !enabled {
        return;
    }
    on_progress(ProgressEvent {
        percent: 15,
        phase: "Pre-Rebuild Checkpoint".into(),
        detail: "Creating read-only Btrfs checkpoint of /persist before activation...".into(),
        log_line: Some(":: Creating automatic pre-rebuild Btrfs snapshot...".into()),
    });
    match crate::snapshot::create_snapshot(cfg, "pre-rebuild") {
        Ok(msg) => {
            on_progress(ProgressEvent {
                percent: 25,
                phase: "Pre-Rebuild Checkpoint".into(),
                detail: msg.clone(),
                log_line: Some(format!(":: {}", msg)),
            });
        }
        Err(err) => {
            // Non-fatal so non-Btrfs development hosts can still activate safely.
            on_progress(ProgressEvent {
                percent: 25,
                phase: "Pre-Rebuild Checkpoint".into(),
                detail: format!("Skipped pre-rebuild snapshot ({})", err),
                log_line: Some(format!("Warning: pre-rebuild snapshot skipped: {}", err)),
            });
        }
    }
}

pub fn activate_closure(
    cfg: &AppConfig,
    preview: &ClosureBuildPreview,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    if preview.dry_run || cfg.dry_run.value {
        return Ok(format!(
            "[Simulation Mode] Simulated system activation ({}).",
            preview.action
        ));
    }

    let canonical_store = fs::canonicalize(&preview.store_path).map_err(|e| {
        cancel_closure_preview(preview);
        format!(
            "failed to verify closure store path {}: {}",
            preview.store_path.display(),
            e
        )
    })?;
    if !canonical_store.starts_with("/nix/store/") {
        cancel_closure_preview(preview);
        return Err(format!(
            "refusing to activate closure outside /nix/store/: {}",
            canonical_store.display()
        ));
    }

    maybe_create_pre_rebuild_snapshot(cfg, on_progress);

    if !is_root() {
        let store_str = canonical_store.display().to_string();
        on_progress(ProgressEvent {
            percent: 30,
            phase: "Activate Closure".into(),
            detail: format!(
                "Activating {} ({}) via strata-priv-helper",
                store_str, preview.action
            ),
            log_line: Some(format!(":: Activating generation ({})", preview.action)),
        });
        let mut cmd = match priv_helper_command(
            false,
            "activate-closure",
            &["--store-path", &store_str, "--action", &preview.action],
        ) {
            Ok(c) => c,
            Err(e) => {
                cancel_closure_preview(preview);
                return Err(e);
            }
        };
        let act_res = run_streaming_command(&mut cmd, "Activate Closure", 30, 100, on_progress);
        cancel_closure_preview(preview);
        return act_res
            .map(|_| {
                record_activation_success(cfg, &preview.action);
                format!("System generation activated ({})", preview.action)
            })
            .map_err(|(err, recent)| {
                if recent.is_empty() {
                    err
                } else {
                    format!("{}\n{}", err, recent.join("\n"))
                }
            });
    }

    let _lock = match FileLock::acquire(&cfg.lock_file.value, true) {
        Ok(l) => l,
        Err(e) => {
            cancel_closure_preview(preview);
            return Err(e);
        }
    };

    on_progress(ProgressEvent {
        percent: 30,
        phase: "Profile Update".into(),
        detail: "Registering new system generation in /nix/var/nix/profiles/system".into(),
        log_line: Some(":: Setting system profile generation".into()),
    });

    let mut set_cmd = Command::new("nix-env");
    set_cmd
        .args(["-p", "/nix/var/nix/profiles/system", "--set"])
        .arg(&canonical_store);
    let set_res = run_streaming_command(&mut set_cmd, "Register Generation", 30, 55, on_progress);
    if let Err((err, _)) = set_res {
        cancel_closure_preview(preview);
        return Err(format!("failed to register system generation: {}", err));
    }

    let switch_bin = canonical_store.join("bin/switch-to-configuration");
    on_progress(ProgressEvent {
        percent: 60,
        phase: "Activating".into(),
        detail: format!("Executing switch-to-configuration {}", preview.action),
        log_line: Some(format!(":: Activating generation ({})", preview.action)),
    });
    let _fwupd_guard = FwupdRefreshSwitchGuard::enter_for_action(&preview.action);
    let mut act_cmd = Command::new(&switch_bin);
    act_cmd.arg(&preview.action);
    let act_res = run_streaming_command(&mut act_cmd, "Activate System", 60, 100, on_progress);
    drop(_fwupd_guard);
    cancel_closure_preview(preview);

    act_res
        .map(|_| {
            record_activation_success(cfg, &preview.action);
            format!("System generation activated ({})", preview.action)
        })
        .map_err(|(err, recent)| {
            if recent.is_empty() {
                err
            } else {
                format!("{}\n{}", err, recent.join("\n"))
            }
        })
}

pub fn rebuild_direct(
    cfg: &AppConfig,
    boot_only: bool,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    let doc = load_manifest(&cfg.manifest_path.value)?;
    if let Err(errs) = validate_manifest(&doc) {
        return Err(format!(
            "Manifest validation failed before rebuild:\n  - {}",
            errs.join("\n  - ")
        ));
    }
    let action = if boot_only { "boot" } else { "switch" };
    let flake_ref = format!("path:{}#strata", cfg.flake_dir.value.display());

    if cfg.dry_run.value {
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: format!("Would run nixos-rebuild {} --flake {}", action, flake_ref),
            log_line: Some(format!(
                "[Simulation Mode] nixos-rebuild {} --flake {}",
                action, flake_ref
            )),
        });
        return Ok(format!(
            "[Simulation Mode] Verified manifest and previewed nixos-rebuild {} --flake {}",
            action, flake_ref
        ));
    }

    maybe_create_pre_rebuild_snapshot(cfg, on_progress);

    let mut cmd = if !is_root() && is_canonical_flake_dir(&cfg.flake_dir.value) {
        let flake_str = cfg.flake_dir.value.display().to_string();
        priv_helper_command(
            false,
            "rebuild",
            &["--flake-dir", &flake_str, "--action", action],
        )?
    } else {
        // Hold parent lock only when not delegating to strata-priv-helper (which locks canonically).
        let _lock = FileLock::acquire(&cfg.lock_file.value, true)?;
        let _fwupd_guard = FwupdRefreshSwitchGuard::enter_for_action(action);
        let mut direct = privileged_command("nixos-rebuild");
        direct.args([action, "--flake", &flake_ref]);
        return run_streaming_command(&mut direct, "nixos-rebuild", 10, 100, on_progress)
            .map(|_| {
                record_activation_success(cfg, action);
                format!("nixos-rebuild {} completed successfully", action)
            })
            .map_err(|(err, recent)| {
                if recent.is_empty() {
                    err
                } else {
                    format!("{}\n{}", err, recent.join("\n"))
                }
            });
    };
    run_streaming_command(&mut cmd, "nixos-rebuild", 10, 100, on_progress)
        .map(|_| {
            record_activation_success(cfg, action);
            format!("nixos-rebuild {} completed successfully", action)
        })
        .map_err(|(err, recent)| {
            if recent.is_empty() {
                err
            } else {
                format!("{}\n{}", err, recent.join("\n"))
            }
        })
}

pub fn check_flake_inputs(cfg: &AppConfig) -> Result<Vec<FlakeInputStatus>, String> {
    let lock_path = cfg.flake_dir.value.join("flake.lock");
    let raw = fs::read_to_string(&lock_path)
        .map_err(|e| format!("failed to read {}: {}", lock_path.display(), e))?;
    let doc = JsonValue::parse(&raw)
        .map_err(|e| format!("failed to parse {}: {}", lock_path.display(), e))?;

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut inputs = Vec::new();
    if let Some(nodes) = doc.get("nodes").and_then(|v| v.as_object()) {
        for (name, node) in nodes {
            if name == "root" {
                continue;
            }
            let rev = node
                .get_path(&["locked", "rev"])
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            let last_modified = node
                .get_path(&["locked", "lastModified"])
                .and_then(|v| v.as_f64())
                .map(|n| n as u64)
                .unwrap_or(0);
            let age_days = if last_modified > 0 && now_secs >= last_modified {
                (now_secs - last_modified) / 86_400
            } else {
                0
            };
            let short_rev = rev.chars().take(12).collect();
            inputs.push(FlakeInputStatus {
                name: name.clone(),
                rev,
                short_rev,
                last_modified,
                age_days,
            });
        }
    }
    Ok(inputs)
}

pub fn update_flake_lock(
    cfg: &AppConfig,
    do_commit: bool,
    do_rebuild: bool,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<FlakeUpdateReport, String> {
    if cfg.dry_run.value {
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: "Simulated flake.lock update".into(),
            log_line: Some(format!(
                "[Simulation Mode] Would update flake inputs in {} (commit={}, rebuild={})",
                cfg.flake_dir.value.display(),
                do_commit,
                do_rebuild
            )),
        });
        return Ok(FlakeUpdateReport {
            changes: Vec::new(),
            committed: false,
            rebuilt: false,
            dry_run: true,
            summary: "[Simulation Mode] Flake update simulated.".into(),
        });
    }

    let lock_path = cfg.flake_dir.value.join("flake.lock");
    let before_raw = fs::read_to_string(&lock_path).unwrap_or_default();
    let needs_priv = !is_root() && !is_writable_path(&cfg.flake_dir.value);

    let (committed, rebuilt) = if needs_priv && is_canonical_flake_dir(&cfg.flake_dir.value) {
        let dir_str = cfg.flake_dir.value.display().to_string();
        let before_head = if do_commit {
            Command::new("git")
                .arg("-C")
                .arg(&cfg.flake_dir.value)
                .args(["rev-parse", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| o.stdout)
        } else {
            None
        };

        let mut args = vec!["--flake-dir", dir_str.as_str()];
        if do_commit {
            args.push("--commit");
        }
        if do_rebuild {
            args.push("--rebuild");
        }
        let mut cmd = priv_helper_command(false, "update-flake", &args)?;
        run_streaming_command(&mut cmd, "Flake Update", 10, 100, on_progress)
            .map_err(|(err, _)| err)?;

        let committed_flag = if do_commit {
            let after_head = Command::new("git")
                .arg("-C")
                .arg(&cfg.flake_dir.value)
                .args(["rev-parse", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| o.stdout);
            matches!((before_head, after_head), (Some(b), Some(a)) if b != a)
        } else {
            false
        };
        if do_rebuild {
            record_activation_success(cfg, "switch");
        }
        (committed_flag, do_rebuild)
    } else {
        if needs_priv {
            return Err(format!(
                "Flake directory '{}' is not writable and is outside canonical system flake paths (/persist/etc/nixos, /etc/nixos); fix permissions or point STRATA_FLAKE_DIR to a writable checkout.",
                cfg.flake_dir.value.display()
            ));
        }

        let _lock = FileLock::acquire(&cfg.lock_file.value, true)?;
        if lock_path.exists() {
            backup_flake_lock_direct(&cfg.flake_dir.value, 5)?;
        }

        let mut cmd = Command::new("nix");
        cmd.args([
            "--extra-experimental-features",
            "nix-command flakes",
            "flake",
            "update",
            "--flake",
        ])
        .arg(&cfg.flake_dir.value);
        run_streaming_command(&mut cmd, "Flake Update", 10, 75, on_progress)
            .map_err(|(err, _)| err)?;

        let mut committed_flag = false;
        if do_commit {
            let add_ok = Command::new("git")
                .arg("-C")
                .arg(&cfg.flake_dir.value)
                .args(["add", "--", "flake.lock"])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            let commit_ok = if add_ok {
                Command::new("git")
                    .arg("-C")
                    .arg(&cfg.flake_dir.value)
                    .args([
                        "commit",
                        "--only",
                        "-m",
                        "chore(flake): update flake.lock",
                        "--",
                        "flake.lock",
                    ])
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false)
            } else {
                false
            };
            committed_flag = commit_ok;
        }

        drop(_lock);

        let mut rebuilt_flag = false;
        if do_rebuild {
            rebuild_direct(cfg, false, on_progress)?;
            rebuilt_flag = true;
        }
        (committed_flag, rebuilt_flag)
    };

    let after_raw = fs::read_to_string(&lock_path).unwrap_or_default();
    let changes = compute_lock_diff(&before_raw, &after_raw);

    let summary = if changes.is_empty() {
        "All flake inputs are already up-to-date.".to_string()
    } else {
        format!(
            "Updated {} flake input(s): {}",
            changes.len(),
            changes
                .iter()
                .map(|c| format!("{} ({} -> {})", c.name, c.before_rev, c.after_rev))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };

    Ok(FlakeUpdateReport {
        changes,
        committed,
        rebuilt,
        dry_run: false,
        summary,
    })
}

fn compute_lock_diff(before: &str, after: &str) -> Vec<FlakeInputChange> {
    let mut out = Vec::new();
    let Ok(b_json) = JsonValue::parse(before) else {
        return out;
    };
    let Ok(a_json) = JsonValue::parse(after) else {
        return out;
    };
    let Some(b_nodes) = b_json.get("nodes").and_then(|v| v.as_object()) else {
        return out;
    };
    let Some(a_nodes) = a_json.get("nodes").and_then(|v| v.as_object()) else {
        return out;
    };

    for (name, a_node) in a_nodes {
        if name == "root" {
            continue;
        }
        let a_rev = a_node
            .get_path(&["locked", "rev"])
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let b_rev = b_nodes
            .iter()
            .find(|(k, _)| k == name)
            .and_then(|(_, v)| v.get_path(&["locked", "rev"]).and_then(|r| r.as_str()))
            .unwrap_or("");
        if a_rev != b_rev && !a_rev.is_empty() {
            out.push(FlakeInputChange {
                name: name.clone(),
                before_rev: b_rev.chars().take(9).collect(),
                after_rev: a_rev.chars().take(9).collect(),
            });
        }
    }
    out
}

pub fn parse_generation_nixos_label(store_path: &str) -> String {
    let base = Path::new(store_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let rest = if base.len() > 33 && base.as_bytes().get(32) == Some(&b'-') {
        &base[33..]
    } else {
        base
    };
    if let Some(idx) = rest.find("nixos-system-") {
        let after = &rest[idx + "nixos-system-".len()..];
        if let Some((_, ver)) = after.split_once('-') {
            if !ver.is_empty() {
                return ver.to_string();
            }
        }
        return after.to_string();
    }
    rest.to_string()
}

pub fn list_generations() -> Vec<SystemGeneration> {
    let profile_dir = env::var("STRATA_SYSTEM_PROFILE_DIR")
        .unwrap_or_else(|_| "/nix/var/nix/profiles".to_string());
    let p_path = Path::new(&profile_dir);
    let current_target = fs::read_link(p_path.join("system"))
        .ok()
        .and_then(|pb| {
            pb.file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default();
    let mut gens = Vec::new();
    if let Ok(entries) = fs::read_dir(p_path) {
        for e in entries.flatten() {
            if let Ok(name) = e.file_name().into_string() {
                if let Some(rest) = name.strip_prefix("system-") {
                    if let Some(num_str) = rest.strip_suffix("-link") {
                        if let Ok(num) = num_str.parse::<u64>() {
                            let current = name == current_target;
                            let store_path = fs::read_link(e.path())
                                .ok()
                                .map(|pb| pb.display().to_string())
                                .unwrap_or_default();
                            let secs = fs::symlink_metadata(e.path())
                                .and_then(|m| m.modified())
                                .ok()
                                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                                .map(|d| d.as_secs())
                                .unwrap_or(0);
                            let nixos_label = parse_generation_nixos_label(&store_path);
                            gens.push(SystemGeneration {
                                generation: num,
                                store_path,
                                current,
                                created_utc: format_unix_timestamp_utc(secs),
                                nixos_label,
                            });
                        }
                    }
                }
            }
        }
    }
    gens.sort_by_key(|g| g.generation);
    gens
}

pub fn diff_system_generations(gen_a_store: &str, gen_b_store: &str) -> Result<String, String> {
    let a = gen_a_store.trim();
    let b = gen_b_store.trim();
    if !a.starts_with("/nix/store/") || !b.starts_with("/nix/store/") {
        return Err("Generation store paths must reside under /nix/store/.".into());
    }
    let pa = Path::new(a);
    let pb = Path::new(b);
    if !pa.exists() || !pb.exists() {
        return Err(
            "One or both generation store paths are no longer present in /nix/store.".into(),
        );
    }
    let out = Command::new("nix")
        .args([
            "--extra-experimental-features",
            "nix-command flakes",
            "store",
            "diff-closures",
        ])
        .arg(pa)
        .arg(pb)
        .output()
        .map_err(|e| format!("failed to run nix store diff-closures: {}", e))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "nix store diff-closures failed".into()
        } else {
            stderr
        });
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(if text.is_empty() {
        "(No package closure differences between these generations.)".into()
    } else {
        text
    })
}

pub fn rollback_generation(
    cfg: &AppConfig,
    target_gen: Option<u64>,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    if cfg.dry_run.value {
        let msg = match target_gen {
            Some(g) => format!(
                "[Simulation Mode] Would roll back to system generation {}",
                g
            ),
            None => "[Simulation Mode] Would roll back to previous system generation".into(),
        };
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: msg.clone(),
            log_line: Some(msg.clone()),
        });
        return Ok(msg);
    }

    if !is_root() {
        let gen_str = target_gen.map(|g| g.to_string());
        let args: Vec<&str> = match gen_str.as_deref() {
            Some(g) => vec!["--generation", g],
            None => Vec::new(),
        };
        let mut cmd = priv_helper_command(false, "rollback", &args)?;
        let success_msg = match target_gen {
            Some(g) => format!("Rolled back to system generation {}", g),
            None => "Rolled back to previous system generation".to_string(),
        };
        return run_streaming_command(&mut cmd, "Rollback", 15, 100, on_progress)
            .map(|_| {
                clear_activation_record(cfg);
                success_msg
            })
            .map_err(|(err, recent)| {
                if recent.is_empty() {
                    err
                } else {
                    format!("{}\n{}", err, recent.join("\n"))
                }
            });
    }

    let _lock = FileLock::acquire(&cfg.lock_file.value, true)?;
    let _fwupd_guard = FwupdRefreshSwitchGuard::enter_for_action("switch");

    if let Some(gen_id) = target_gen {
        let gen_str = gen_id.to_string();
        let mut sw = Command::new("nix-env");
        sw.args([
            "-p",
            "/nix/var/nix/profiles/system",
            "--switch-generation",
            &gen_str,
        ]);
        run_streaming_command(&mut sw, "Switch Generation", 20, 60, on_progress)
            .map_err(|(err, _)| format!("failed to switch to generation {}: {}", gen_id, err))?;

        let mut act = Command::new("/nix/var/nix/profiles/system/bin/switch-to-configuration");
        act.arg("switch");
        run_streaming_command(&mut act, "Activate Generation", 60, 100, on_progress)
            .map(|_| {
                clear_activation_record(cfg);
                format!("Rolled back to system generation {}", gen_id)
            })
            .map_err(|(err, _)| format!("failed to activate generation {}: {}", gen_id, err))
    } else {
        let mut cmd = Command::new("nixos-rebuild");
        cmd.args(["switch", "--rollback"]);
        run_streaming_command(&mut cmd, "Rollback", 15, 100, on_progress)
            .map(|_| {
                clear_activation_record(cfg);
                "Rolled back to previous system generation".into()
            })
            .map_err(|(err, _)| format!("rollback failed: {}", err))
    }
}

pub fn clean_system(
    cfg: &AppConfig,
    retention: CleanRetention,
    optimise: bool,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    let delete_arg = match &retention {
        CleanRetention::KeepCount(n) => {
            if *n == 0 {
                return Err("Keep count must be at least 1.".into());
            }
            format!("+{}", n)
        }
        CleanRetention::KeepSince(s) => {
            let trimmed = s.trim();
            let valid_days = trimmed
                .strip_suffix('d')
                .and_then(|n| n.parse::<u32>().ok())
                .map(|n| n >= 1)
                .unwrap_or(false);
            if trimmed != "old" && !valid_days {
                return Err(
                    "Invalid retention duration: expected 'old' or '<positive-integer>d' (e.g. 14d)."
                        .into(),
                );
            }
            trimmed.to_string()
        }
    };

    if cfg.dry_run.value {
        let msg = format!(
            "[Simulation Mode] Would delete generations '{}' (preserving current) and run nix-collect-garbage{}",
            delete_arg,
            if optimise { " + nix store optimise" } else { "" }
        );
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: msg.clone(),
            log_line: Some(msg.clone()),
        });
        return Ok(msg);
    }

    if !is_root() {
        let mut args = vec!["--delete-arg", delete_arg.as_str()];
        if optimise {
            args.push("--optimise");
        }
        let mut cmd = priv_helper_command(false, "clean-generations", &args)?;
        return run_streaming_command(&mut cmd, "Clean System", 10, 100, on_progress)
            .map(|_| "System generations pruned and Nix store cleaned.".into())
            .map_err(|(err, recent)| {
                if recent.is_empty() {
                    err
                } else {
                    format!("{}\n{}", err, recent.join("\n"))
                }
            });
    }

    let _lock = FileLock::acquire(&cfg.lock_file.value, true)?;

    let mut env_cmd = Command::new("nix-env");
    env_cmd.args([
        "-p",
        "/nix/var/nix/profiles/system",
        "--delete-generations",
        &delete_arg,
    ]);
    run_streaming_command(&mut env_cmd, "Prune Generations", 10, 40, on_progress)
        .map_err(|(err, _)| format!("generation pruning failed: {}", err))?;

    let mut gc_cmd = Command::new("nix-collect-garbage");
    run_streaming_command(
        &mut gc_cmd,
        "Garbage Collect",
        40,
        if optimise { 80 } else { 100 },
        on_progress,
    )
    .map_err(|(err, _)| format!("nix-collect-garbage failed: {}", err))?;

    if optimise {
        let mut opt_cmd = Command::new("nix");
        opt_cmd.args([
            "--extra-experimental-features",
            "nix-command flakes",
            "store",
            "optimise",
        ]);
        run_streaming_command(&mut opt_cmd, "Optimise Store", 80, 100, on_progress)
            .map_err(|(err, _)| format!("nix store optimise failed: {}", err))?;
    }

    Ok("System generations pruned and Nix store cleaned.".into())
}

pub fn update_user_password(
    cfg: &AppConfig,
    username: &str,
    pw1: &str,
    pw2: &str,
) -> Result<String, String> {
    let user = username.trim();
    if !is_valid_username(user) || reserved_usernames().contains(&user) {
        return Err(format!(
            "invalid or reserved username '{}' (must match ^[a-z_][a-z0-9_-]{{0,30}}$ and not be a reserved system account)",
            user
        ));
    }
    if pw1.is_empty() {
        return Err("Password cannot be empty.".into());
    }
    if pw1 != pw2 {
        return Err("Passwords do not match.".into());
    }

    let secrets_dir = cfg.persist_root.value.join("secrets");
    let passwd_file = secrets_dir.join(format!("{}.passwd", user));

    if cfg.dry_run.value {
        return Ok(format!(
            "[Simulation Mode] Would hash password for '{}' and write {} (mode 0600)",
            user,
            passwd_file.display()
        ));
    }

    let hash = hash_password(pw1)?;
    let content = format!("{}\n", hash);
    match write_secret_file_direct(&passwd_file, content.as_bytes()) {
        Ok(()) => {}
        Err(e) if !is_root() && is_permission_denied(&e) => {
            let p_str = passwd_file.display().to_string();
            run_priv_op(
                "write-secret",
                &["--path", &p_str],
                Some(content.as_bytes()),
            )?;
        }
        Err(e) => {
            return Err(format!("failed to write {}: {}", passwd_file.display(), e));
        }
    }

    Ok(format!(
        "Updated persistent yescrypt password hash at {} (mode 0600)",
        passwd_file.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConfigOverrides;
    use crate::state::{add_packages, initialize_manifest_from_template};
    use std::collections::BTreeMap;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn test_status_diff_generations_and_password_update() {
        let dir = env::temp_dir().join(format!("strata-lifecycle-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let persist = dir.join("persist");
        fs::create_dir_all(&persist).unwrap();

        let overrides = ConfigOverrides {
            flake_dir: Some(dir.clone()),
            manifest_path: Some(dir.join("manifest.json")),
            persist_root: Some(persist.clone()),
            lock_file: Some(dir.join("strata.lock")),
            ..Default::default()
        };
        let cfg = AppConfig::resolve_with_env(&overrides, &BTreeMap::new()).unwrap();
        initialize_manifest_from_template(&cfg).unwrap();

        let st = get_system_status(&cfg);
        assert!(st.manifest_valid);
        assert_eq!(st.hostname, "strata");

        // Mutate manifest to create .bak and verify diff
        add_packages(&cfg, &["ripgrep".into()]).unwrap();
        let diff = get_manifest_diff(&cfg).unwrap();
        assert!(diff.has_backup);
        assert!(diff.changed);
        assert!(diff.changes.iter().any(|c| c.key == "extraPackages"));

        // Password update writes 0600 secret
        update_user_password(&cfg, "alice", "secret-pw-1", "secret-pw-1").unwrap();
        let pw_file = persist.join("secrets/alice.passwd");
        assert!(pw_file.exists());
        assert_eq!(
            fs::metadata(&pw_file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(update_user_password(&cfg, "root", "pw", "pw").is_err());
        assert!(update_user_password(&cfg, "alice", "pw1", "pw2").is_err());

        // Flake inputs check
        fs::write(
            dir.join("flake.lock"),
            r#"{"nodes":{"nixpkgs":{"locked":{"rev":"abcdef1234567890","lastModified":1760000000}},"root":{"inputs":{"nixpkgs":"nixpkgs"}}},"root":"root","version":7}"#,
        )
        .unwrap();
        let inputs = check_flake_inputs(&cfg).unwrap();
        assert_eq!(inputs.len(), 1);
        assert_eq!(inputs[0].name, "nixpkgs");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_pending_clears_when_activated_manifest_matches_despite_stale_bak() {
        let dir = env::temp_dir().join(format!("strata-lifecycle-act-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let overrides = ConfigOverrides {
            flake_dir: Some(dir.clone()),
            manifest_path: Some(dir.join("manifest.json")),
            persist_root: Some(dir.join("persist")),
            lock_file: Some(dir.join("strata.lock")),
            ..Default::default()
        };
        let cfg = AppConfig::resolve_with_env(&overrides, &BTreeMap::new()).unwrap();

        // Sparse working manifest with transient installer key and non-default profile
        fs::write(
            &cfg.manifest_path.value,
            r#"{
  "schemaVersion": 2,
  "hostname": "strata-box",
  "username": "alice",
  "profile": "gaming",
  "storage": { "disk": "/dev/nvme0n1" },
  "passwordHash": "$y$j9T$ignored$hash"
}
"#,
        )
        .unwrap();
        // Stale .bak left behind from an older edit
        fs::write(
            cfg.manifest_path.value.with_extension("json.bak"),
            r#"{"schemaVersion":2,"hostname":"old-host","username":"alice","storage":{"disk":"/dev/nvme0n1"}}"#,
        )
        .unwrap();

        // Activated manifest from NixOS has all expanded defaults + gaming profile defaults
        // (`features.gaming = true`, `desktop.audioProfile = "low-latency"`, `performance.gamemode = true`) and different key order
        let mut act = default_manifest_template();
        act.set("profile", JsonValue::String("gaming".into()));
        act.set("username", JsonValue::String("alice".into()));
        act.set("hostname", JsonValue::String("strata-box".into()));
        act.set_path(
            &["storage", "disk"],
            JsonValue::String("/dev/nvme0n1".into()),
        );
        act.set_path(&["features", "gaming"], JsonValue::Bool(true));
        act.set_path(
            &["desktop", "audioProfile"],
            JsonValue::String("low-latency".into()),
        );
        act.set_path(&["performance", "gamemode"], JsonValue::Bool(true));
        let act_path = dir.join("activated-manifest.json");
        fs::write(&act_path, format!("{}\n", act.to_string_compact())).unwrap();

        let diff = get_manifest_diff_with_paths(&cfg, Some(&act_path), None, None).unwrap();
        assert!(diff.has_backup);
        assert!(
            !diff.changed,
            "expected Synced, got changes: {:?}",
            diff.changes
        );
        assert_eq!(diff.pending_state, PendingState::Synced);
        assert_eq!(diff.source, DiffSource::ActivatedGeneration);
        assert!(diff.changes.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_pending_detects_leaf_diff_and_staged_boot() {
        let dir =
            env::temp_dir().join(format!("strata-lifecycle-boot-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let overrides = ConfigOverrides {
            flake_dir: Some(dir.clone()),
            manifest_path: Some(dir.join("manifest.json")),
            persist_root: Some(dir.join("persist")),
            lock_file: Some(dir.join("strata.lock")),
            ..Default::default()
        };
        let cfg = AppConfig::resolve_with_env(&overrides, &BTreeMap::new()).unwrap();
        initialize_manifest_from_template(&cfg).unwrap();

        let act_path = dir.join("activated-manifest.json");
        fs::copy(&cfg.manifest_path.value, &act_path).unwrap();

        // Change theme.palette in manifest.json
        let mut doc = load_manifest(&cfg.manifest_path.value).unwrap();
        doc.set_path(
            &["theme", "palette"],
            JsonValue::String("alabaster-ink".into()),
        );
        fs::write(
            &cfg.manifest_path.value,
            format!("{}\n", doc.to_string_pretty()),
        )
        .unwrap();

        let diff = get_manifest_diff_with_paths(&cfg, Some(&act_path), None, None).unwrap();
        assert!(diff.changed);
        assert_eq!(diff.pending_state, PendingState::RebuildNeeded);
        assert_eq!(diff.source, DiffSource::ActivatedGeneration);
        assert_eq!(diff.changes.len(), 1);
        assert_eq!(diff.changes[0].key, "theme.palette");

        // Stage the updated manifest in the next-boot profile
        let staged_path = dir.join("staged-manifest.json");
        fs::copy(&cfg.manifest_path.value, &staged_path).unwrap();
        let diff_boot =
            get_manifest_diff_with_paths(&cfg, Some(&act_path), Some(&staged_path), None).unwrap();
        assert!(diff_boot.changed);
        assert_eq!(diff_boot.pending_state, PendingState::RebootRequired);
        assert_eq!(diff_boot.source, DiffSource::ActivatedGeneration);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_recorded_activation_clears_pending_without_etc_file() {
        let dir = env::temp_dir().join(format!("strata-lifecycle-rec-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let overrides = ConfigOverrides {
            flake_dir: Some(dir.clone()),
            manifest_path: Some(dir.join("manifest.json")),
            persist_root: Some(dir.join("persist")),
            lock_file: Some(dir.join("strata.lock")),
            ..Default::default()
        };
        let cfg = AppConfig::resolve_with_env(&overrides, &BTreeMap::new()).unwrap();
        initialize_manifest_from_template(&cfg).unwrap();
        add_packages(&cfg, &["ripgrep".into()]).unwrap();

        let state_path = dir.join("activation-state.json");
        let before = get_manifest_diff_with_paths(&cfg, None, None, Some(&state_path)).unwrap();
        assert!(before.changed);
        assert_eq!(before.pending_state, PendingState::RebuildNeeded);
        assert_eq!(before.source, DiffSource::BackupFallback);

        record_activation_success_at(&cfg, "switch", Some(&state_path));
        let after = get_manifest_diff_with_paths(&cfg, None, None, Some(&state_path)).unwrap();
        assert!(!after.changed);
        assert_eq!(after.pending_state, PendingState::Synced);
        assert_eq!(after.source, DiffSource::RecordedActivation);
        assert!(after.changes.is_empty());

        clear_activation_record_at(&cfg, Some(&state_path));
        let after_clear =
            get_manifest_diff_with_paths(&cfg, None, None, Some(&state_path)).unwrap();
        assert!(after_clear.changed);
        assert_eq!(after_clear.source, DiffSource::BackupFallback);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_generation_label_parser_and_diff_guard() {
        let lbl = parse_generation_nixos_label(
            "/nix/store/khgk7kgd9yr97p8a3dp5k2dlkwqkj6ya-nixos-system-strata-26.11.20261121.2786a2a",
        );
        assert_eq!(lbl, "26.11.20261121.2786a2a");
        assert!(diff_system_generations("/etc/passwd", "/nix/store/missing").is_err());
        assert!(
            diff_system_generations("/nix/store/nonexistent-a", "/nix/store/nonexistent-b")
                .is_err()
        );
    }

    #[test]
    fn test_canonicalize_manifest_for_diff_matches_expanded_profile_defaults() {
        // A sparse laptop manifest omitting profile-derived defaults must NOT show false drift
        // against the fully-materialized activated-manifest.json produced by modules/options.nix.
        let sparse_laptop = JsonValue::parse(
            r#"{
              "schemaVersion": 2,
              "profile": "laptop",
              "storage": { "disk": "/dev/nvme0n1" },
              "security": { "hardening": "strict" },
              "features": { "printing": true }
            }"#,
        )
        .unwrap();

        let mut activated_laptop = canonicalize_manifest_for_diff(&sparse_laptop);
        // Simulate explicit values emitted by NixOS modules/options.nix for laptop + strict + printing
        activated_laptop.set_path(&["hardware", "thunderbolt"], JsonValue::Bool(true));
        activated_laptop.set_path(&["hardware", "sensors"], JsonValue::Bool(true));
        activated_laptop.set_path(&["security", "apparmor"], JsonValue::Bool(true));
        activated_laptop.set_path(&["network", "mdns"], JsonValue::Bool(true));
        activated_laptop.set_path(&["network", "macRandomization"], JsonValue::Bool(true));
        activated_laptop.set_path(&["performance", "thermald"], JsonValue::Bool(true));
        activated_laptop.set_path(
            &["performance", "nixDaemonIsolation"],
            JsonValue::Bool(true),
        );

        let canon_sparse = canonicalize_manifest_for_diff(&sparse_laptop);
        let canon_act = canonicalize_manifest_for_diff(&activated_laptop);
        assert!(
            json_semantically_eq(&canon_sparse, &canon_act),
            "sparse laptop manifest should match materialized NixOS defaults without drift"
        );
    }
}
