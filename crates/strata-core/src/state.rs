//! Transactional Declarative State Mutation Engine
//! (`pkg`, `persist`, `feature`, `profile`, `ssh`, `display`, `setup`, raw JSON).

use crate::config::AppConfig;
use crate::contract::{
    dns_modes, hardening_levels, kernels, palettes, persistence_presets, profiles, schedulers,
    virt_types,
};
use crate::json::JsonValue;
use crate::lock::{is_permission_denied, is_root, is_writable_path, run_priv_op, sha256_hex, FileLock};
use crate::schema::{
    is_valid_pkg_attr, is_valid_port_spec, is_valid_rtt, is_valid_ssh_key,
    is_valid_system_persist_path, is_valid_user_persist_path, normalize_to_v2, validate_manifest,
    DESKTOP_MOTION_PROFILES, DSCP_MODES, FEATURES, ROTATIONS, VRR_MODES,
};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub struct SaveOutcome {
    pub message: String,
    pub dry_run: bool,
    pub manifest_json: String,
    pub backup_path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateError {
    Validation(Vec<String>),
    Locked(String),
    Io(String),
    InvalidInput(String),
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StateError::Validation(errs) => {
                write!(f, "Manifest validation failed:\n  - {}", errs.join("\n  - "))
            }
            StateError::Locked(msg) => write!(f, "Concurrency lock active: {}", msg),
            StateError::Io(msg) => write!(f, "{}", msg),
            StateError::InvalidInput(msg) => write!(f, "{}", msg),
        }
    }
}

pub fn load_manifest(path: &Path) -> Result<JsonValue, String> {
    if !path.exists() {
        return Err(format!("manifest file not found at {}", path.display()));
    }
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {}", path.display(), e))?;
    JsonValue::parse(&raw).map_err(|e| format!("invalid JSON in {}: {}", path.display(), e))
}

pub fn default_manifest_template() -> JsonValue {
    let example = include_str!(env!("STRATA_MANIFEST_EXAMPLE_JSON"));
    JsonValue::parse(example).unwrap_or_else(|_| JsonValue::Object(Vec::new()))
}

pub fn load_or_default_manifest(cfg: &AppConfig) -> JsonValue {
    load_manifest(&cfg.manifest_path.value).unwrap_or_else(|_| default_manifest_template())
}

fn manifest_disk_hash(path: &Path) -> Result<String, StateError> {
    match fs::read(path) {
        Ok(bytes) => Ok(sha256_hex(&bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok("absent".to_string()),
        Err(e) => Err(StateError::Io(format!(
            "failed to read {} for CAS hash: {}",
            path.display(),
            e
        ))),
    }
}

fn can_write_manifest_directly(target: &Path) -> bool {
    if is_root() {
        return true;
    }
    if target.exists() {
        is_writable_path(target)
    } else if let Some(parent) = target.parent() {
        parent.exists() && is_writable_path(parent)
    } else {
        false
    }
}

/// Transactional read-modify-write on `manifest.json`:
/// - Direct writes acquire `FileLock::acquire_strict` BEFORE reading.
/// - Privileged writes compute the SHA-256 of the base file and enforce compare-and-swap
///   under `/run/lock/strata.lock` inside `strata-priv-helper`.
pub fn mutate_manifest<F>(
    cfg: &AppConfig,
    summary_msg: &str,
    mutate_fn: F,
) -> Result<SaveOutcome, StateError>
where
    F: FnOnce(&mut JsonValue) -> Result<(), StateError>,
{
    mutate_manifest_inner(cfg, summary_msg, false, mutate_fn)
}

/// Like [`mutate_manifest`], but seeds from [`default_manifest_template`] if `manifest.json`
/// does not yet exist on disk (preserving `expected_hash = "absent"` CAS protection).
pub fn mutate_manifest_or_default<F>(
    cfg: &AppConfig,
    summary_msg: &str,
    mutate_fn: F,
) -> Result<SaveOutcome, StateError>
where
    F: FnOnce(&mut JsonValue) -> Result<(), StateError>,
{
    mutate_manifest_inner(cfg, summary_msg, true, mutate_fn)
}

fn mutate_manifest_inner<F>(
    cfg: &AppConfig,
    summary_msg: &str,
    allow_default: bool,
    mutate_fn: F,
) -> Result<SaveOutcome, StateError>
where
    F: FnOnce(&mut JsonValue) -> Result<(), StateError>,
{
    let target = &cfg.manifest_path.value;
    let load_doc = || -> Result<JsonValue, StateError> {
        if allow_default && !target.exists() {
            Ok(default_manifest_template())
        } else {
            load_manifest(target).map_err(StateError::Io)
        }
    };

    if !cfg.dry_run.value && can_write_manifest_directly(target) {
        let _lock = FileLock::acquire_strict(&cfg.lock_file.value, true).map_err(StateError::Locked)?;
        let mut doc = load_doc()?;
        mutate_fn(&mut doc)?;
        if let Err(errs) = validate_manifest(&doc) {
            return Err(StateError::Validation(errs));
        }
        let pretty = format!("{}\n", doc.to_string_pretty());
        let backup_path = atomic_write_manifest_file(target, pretty.as_bytes()).map_err(|e| {
            StateError::Io(format!("failed to write {}: {}", target.display(), e))
        })?;
        return Ok(SaveOutcome {
            message: summary_msg.to_string(),
            dry_run: false,
            manifest_json: pretty,
            backup_path,
        });
    }

    let expected_hash = manifest_disk_hash(target)?;
    let mut doc = load_doc()?;
    mutate_fn(&mut doc)?;
    save_manifest_atomic_cas(cfg, &doc, Some(&expected_hash), summary_msg)
}

pub fn save_manifest_atomic(
    cfg: &AppConfig,
    doc: &JsonValue,
    summary_msg: &str,
) -> Result<SaveOutcome, StateError> {
    let expected = manifest_disk_hash(&cfg.manifest_path.value).ok();
    save_manifest_atomic_cas(cfg, doc, expected.as_deref(), summary_msg)
}

pub fn save_manifest_atomic_cas(
    cfg: &AppConfig,
    doc: &JsonValue,
    expected_hash: Option<&str>,
    summary_msg: &str,
) -> Result<SaveOutcome, StateError> {
    if let Err(errs) = validate_manifest(doc) {
        return Err(StateError::Validation(errs));
    }

    let pretty = format!("{}\n", doc.to_string_pretty());

    if cfg.dry_run.value {
        return Ok(SaveOutcome {
            message: format!("[Simulation Mode] {}", summary_msg),
            dry_run: true,
            manifest_json: pretty,
            backup_path: None,
        });
    }

    let target = &cfg.manifest_path.value;
    if can_write_manifest_directly(target) {
        let _lock = FileLock::acquire_strict(&cfg.lock_file.value, true).map_err(StateError::Locked)?;
        if let Some(exp) = expected_hash {
            let cur = manifest_disk_hash(target)?;
            if cur != exp {
                return Err(StateError::Locked(
                    "manifest.json was modified concurrently on disk; reload and retry".into(),
                ));
            }
        }
        match atomic_write_manifest_file(target, pretty.as_bytes()) {
            Ok(backup_path) => {
                return Ok(SaveOutcome {
                    message: summary_msg.to_string(),
                    dry_run: false,
                    manifest_json: pretty,
                    backup_path,
                });
            }
            Err(e) if !is_root() && is_permission_denied(&e) => {
                // Fall through to privileged helper below.
            }
            Err(e) => {
                return Err(StateError::Io(format!(
                    "failed to write {}: {}",
                    target.display(),
                    e
                )));
            }
        }
    }

    let target_str = target.display().to_string();
    let lock_str = cfg.lock_file.value.display().to_string();
    let mut priv_args = vec!["--target", &target_str, "--lock-file", &lock_str];
    if let Some(exp) = expected_hash {
        priv_args.push("--expected-hash");
        priv_args.push(exp);
    }
    run_priv_op("write-manifest", &priv_args, Some(pretty.as_bytes())).map_err(|err| {
        if err.contains("holds the lock") || err.contains("concurrent modification") {
            StateError::Locked(err)
        } else {
            StateError::Io(err)
        }
    })?;
    let bak = target.with_extension("json.bak");
    let backup_path = if bak.exists() { Some(bak) } else { None };

    Ok(SaveOutcome {
        message: summary_msg.to_string(),
        dry_run: false,
        manifest_json: pretty,
        backup_path,
    })
}

/// Atomically writes `content` to `target` via unique `.tmp` + `rename`, creating a `.bak` backup if `target` exists.
pub fn atomic_write_manifest_file(target: &Path, content: &[u8]) -> io::Result<Option<PathBuf>> {
    if let Ok(meta) = fs::symlink_metadata(target) {
        if meta.file_type().is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("refusing to write manifest through symlink {}", target.display()),
            ));
        }
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }

    let backup_path = if target.exists() {
        let bak = target.with_extension("json.bak");
        let bak_is_symlink = fs::symlink_metadata(&bak)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        if !bak_is_symlink {
            let _ = fs::copy(target, &bak);
            Some(bak)
        } else {
            None
        }
    } else {
        None
    };

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let fname = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("manifest.json");
    let tmp = target.with_file_name(format!(".{}.{}.{}.tmp", fname, std::process::id(), nanos));
    let write_res = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(&tmp)
        .and_then(|mut f| {
            f.write_all(content)?;
            let _ = f.set_permissions(fs::Permissions::from_mode(0o644));
            f.sync_all()
        });
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }

    Ok(backup_path)
}

pub fn initialize_manifest_from_template(cfg: &AppConfig) -> Result<SaveOutcome, StateError> {
    let doc = default_manifest_template();
    save_manifest_atomic(
        cfg,
        &doc,
        &format!(
            "Initialized Schema v2 manifest at {}",
            cfg.manifest_path.value.display()
        ),
    )
}

// ── Packages ────────────────────────────────────────────────────────────────

pub fn list_packages(doc: &JsonValue) -> Vec<String> {
    doc.get("extraPackages")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

pub fn add_packages(cfg: &AppConfig, pkgs: &[String]) -> Result<SaveOutcome, StateError> {
    if pkgs.is_empty() {
        return Err(StateError::InvalidInput(
            "Enter at least one Nix package attribute name to add.".into(),
        ));
    }
    let mut cleaned = Vec::new();
    for raw in pkgs {
        let pkg = raw.trim();
        if pkg.is_empty() {
            continue;
        }
        if !is_valid_pkg_attr(pkg) {
            return Err(StateError::InvalidInput(format!(
                "invalid package attribute '{}': must contain only alphanumeric, '_', '-', '+', or '.' characters",
                pkg
            )));
        }
        cleaned.push(pkg.to_string());
    }
    if cleaned.is_empty() {
        return Err(StateError::InvalidInput(
            "Enter at least one valid Nix package attribute name.".into(),
        ));
    }

    mutate_manifest(
        cfg,
        &format!("Added package(s): {}", cleaned.join(", ")),
        |doc| {
            let mut list = list_packages(doc);
            for pkg in &cleaned {
                if !list.contains(pkg) {
                    list.push(pkg.clone());
                }
            }
            let json_arr = JsonValue::Array(list.into_iter().map(JsonValue::String).collect());
            doc.set("extraPackages", json_arr);
            Ok(())
        },
    )
}

pub fn remove_packages(cfg: &AppConfig, pkgs: &[String]) -> Result<SaveOutcome, StateError> {
    if pkgs.is_empty() {
        return Err(StateError::InvalidInput(
            "Specify at least one package name to remove.".into(),
        ));
    }
    mutate_manifest(
        cfg,
        &format!("Removed package(s): {}", pkgs.join(", ")),
        |doc| {
            let list: Vec<String> = list_packages(doc)
                .into_iter()
                .filter(|s| !pkgs.iter().any(|rm| rm.trim() == s))
                .collect();
            let json_arr = JsonValue::Array(list.into_iter().map(JsonValue::String).collect());
            doc.set("extraPackages", json_arr);
            Ok(())
        },
    )
}

// ── Selective Persistence ───────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersistScope {
    System,
    User,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersistKind {
    Directory,
    File,
}

#[derive(Clone, Debug)]
pub struct PersistenceStatus {
    pub preset: String,
    pub persist_root: String,
    pub system_directories: Vec<String>,
    pub system_files: Vec<String>,
    pub user_directories: Vec<String>,
    pub user_files: Vec<String>,
}

fn extract_string_list(doc: &JsonValue, path: &[&str]) -> Vec<String> {
    doc.get_path(path)
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

pub fn get_persistence_status(cfg: &AppConfig, doc: &JsonValue) -> PersistenceStatus {
    let preset = doc
        .get_path(&["persistence", "preset"])
        .and_then(|v| v.as_str())
        .unwrap_or("workstation")
        .to_string();
    PersistenceStatus {
        preset,
        persist_root: cfg.persist_root.value.display().to_string(),
        system_directories: extract_string_list(doc, &["persistence", "directories"]),
        system_files: extract_string_list(doc, &["persistence", "files"]),
        user_directories: extract_string_list(doc, &["persistence", "user", "directories"]),
        user_files: extract_string_list(doc, &["persistence", "user", "files"]),
    }
}

pub fn set_persistence_preset(cfg: &AppConfig, preset: &str) -> Result<SaveOutcome, StateError> {
    if !persistence_presets().contains(&preset) {
        return Err(StateError::InvalidInput(format!(
            "invalid persistence preset '{}'. Expected one of: {}",
            preset,
            persistence_presets().join(", ")
        )));
    }
    mutate_manifest(
        cfg,
        &format!("Persistence preset set to '{}'", preset),
        |doc| {
            doc.set_path(&["persistence", "preset"], JsonValue::String(preset.into()));
            Ok(())
        },
    )
}

pub fn check_builtin_ledger_conflict(
    scope: PersistScope,
    kind: PersistKind,
    path: &str,
) -> Option<String> {
    let ledger_path = std::env::var("STRATA_PERSISTENCE_JSON")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/etc/strata/persistence.json"));
    let raw = fs::read_to_string(&ledger_path).ok()?;
    let ledger = JsonValue::parse(&raw).ok()?;
    let opposite_key = match (scope, kind) {
        (PersistScope::System, PersistKind::Directory) => "systemFiles",
        (PersistScope::System, PersistKind::File) => "systemDirectories",
        (PersistScope::User, PersistKind::Directory) => "userFiles",
        (PersistScope::User, PersistKind::File) => "userDirectories",
    };
    let conflicts = ledger
        .get(opposite_key)
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().any(|x| x.as_str() == Some(path)))
        .unwrap_or(false);
    if conflicts {
        let kind_word = match kind {
            PersistKind::Directory => "directory",
            PersistKind::File => "file",
        };
        let opposite_word = match kind {
            PersistKind::Directory => "file",
            PersistKind::File => "directory",
        };
        Some(format!(
            "'{}' is already managed by StrataOS as a built-in persistent {} — cannot declare it as a {}",
            path, opposite_word, kind_word
        ))
    } else {
        None
    }
}

fn check_persist_fs_kind(
    check_path: &Path,
    kind: PersistKind,
    display_path: &str,
) -> Result<(), StateError> {
    if let Ok(meta) = fs::symlink_metadata(check_path) {
        if kind == PersistKind::Directory && meta.file_type().is_file() {
            return Err(StateError::InvalidInput(format!(
                "'{}' is a regular file on disk ({}) — add it as a File instead of a Directory",
                display_path,
                check_path.display()
            )));
        }
        if kind == PersistKind::File && meta.file_type().is_dir() {
            return Err(StateError::InvalidInput(format!(
                "'{}' is a directory on disk ({}) — add it as a Directory instead of a File",
                display_path,
                check_path.display()
            )));
        }
    }
    Ok(())
}

pub fn add_persist_path(
    cfg: &AppConfig,
    scope: PersistScope,
    kind: PersistKind,
    raw_path: &str,
) -> Result<SaveOutcome, StateError> {
    let path = raw_path.trim();
    match scope {
        PersistScope::System => {
            if !is_valid_system_persist_path(path) {
                return Err(StateError::InvalidInput(format!(
                    "invalid system persistence path '{}': must be a normalized absolute path without '..', '//', trailing '/', or '/persist'",
                    path
                )));
            }
        }
        PersistScope::User => {
            if !is_valid_user_persist_path(path) {
                return Err(StateError::InvalidInput(format!(
                    "invalid user persistence path '{}': must be a normalized path relative to $HOME without leading '/', '.', '..', or trailing '/'",
                    path
                )));
            }
        }
    }

    let key_path: Vec<&str> = match (scope, kind) {
        (PersistScope::System, PersistKind::Directory) => vec!["persistence", "directories"],
        (PersistScope::System, PersistKind::File) => vec!["persistence", "files"],
        (PersistScope::User, PersistKind::Directory) => vec!["persistence", "user", "directories"],
        (PersistScope::User, PersistKind::File) => vec!["persistence", "user", "files"],
    };
    let opposite_key_path: Vec<&str> = match (scope, kind) {
        (PersistScope::System, PersistKind::Directory) => vec!["persistence", "files"],
        (PersistScope::System, PersistKind::File) => vec!["persistence", "directories"],
        (PersistScope::User, PersistKind::Directory) => vec!["persistence", "user", "files"],
        (PersistScope::User, PersistKind::File) => vec!["persistence", "user", "directories"],
    };

    let summary = format!(
        "Added persistent {} {} '{}'",
        match scope {
            PersistScope::System => "system",
            PersistScope::User => "user",
        },
        match kind {
            PersistKind::Directory => "directory",
            PersistKind::File => "file",
        },
        path
    );
    mutate_manifest(cfg, &summary, |doc| {
        if extract_string_list(doc, &opposite_key_path)
            .iter()
            .any(|x| x == path)
        {
            let msg = match kind {
                PersistKind::Directory => format!(
                    "'{}' is already declared as a persistent file — remove it from files before adding as a directory",
                    path
                ),
                PersistKind::File => format!(
                    "'{}' is already declared as a persistent directory — remove it from directories before adding as a file",
                    path
                ),
            };
            return Err(StateError::InvalidInput(msg));
        }

        if let Some(conflict_msg) = check_builtin_ledger_conflict(scope, kind, path) {
            return Err(StateError::InvalidInput(conflict_msg));
        }

        match scope {
            PersistScope::System => {
                check_persist_fs_kind(Path::new(path), kind, path)?;
                let persist_target = cfg.persist_root.value.join(path.trim_start_matches('/'));
                check_persist_fs_kind(&persist_target, kind, path)?;
            }
            PersistScope::User => {
                let username = doc
                    .get("username")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let live_home = if is_root() {
                    username.map(|u| PathBuf::from("/home").join(u))
                } else {
                    std::env::var("HOME")
                        .ok()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .map(PathBuf::from)
                        .or_else(|| username.map(|u| PathBuf::from("/home").join(u)))
                };
                let display_path = format!("~/{}", path);
                if let Some(home_dir) = live_home {
                    check_persist_fs_kind(&home_dir.join(path), kind, &display_path)?;
                }
                if let Some(u) = username {
                    let persist_target = cfg.persist_root.value.join("homes").join(u).join(path);
                    check_persist_fs_kind(&persist_target, kind, &display_path)?;
                }
            }
        }

        let mut list = extract_string_list(doc, &key_path);
        if !list.iter().any(|x| x == path) {
            list.push(path.to_string());
        }
        doc.set_path(
            &key_path,
            JsonValue::Array(list.into_iter().map(JsonValue::String).collect()),
        );
        Ok(())
    })
}

pub fn remove_persist_path(
    cfg: &AppConfig,
    scope: PersistScope,
    kind: PersistKind,
    raw_path: &str,
) -> Result<SaveOutcome, StateError> {
    let path = raw_path.trim();
    let key_path: Vec<&str> = match (scope, kind) {
        (PersistScope::System, PersistKind::Directory) => vec!["persistence", "directories"],
        (PersistScope::System, PersistKind::File) => vec!["persistence", "files"],
        (PersistScope::User, PersistKind::Directory) => vec!["persistence", "user", "directories"],
        (PersistScope::User, PersistKind::File) => vec!["persistence", "user", "files"],
    };

    mutate_manifest(
        cfg,
        &format!("Removed persistent path '{}'", path),
        |doc| {
            let mut list = extract_string_list(doc, &key_path);
            list.retain(|x| x != path);
            doc.set_path(
                &key_path,
                JsonValue::Array(list.into_iter().map(JsonValue::String).collect()),
            );
            Ok(())
        },
    )
}

// ── Features ────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct FeatureStatus {
    pub name: &'static str,
    pub enabled: bool,
    pub description: &'static str,
}

pub fn list_features(doc: &JsonValue) -> Vec<FeatureStatus> {
    let profile = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop");
    FEATURES
        .iter()
        .map(|&feat| {
            let default_val = match feat {
                "gaming" => profile == "gaming",
                "flatpak" | "bluetooth" | "shell" => true,
                _ => false,
            };
            let enabled = doc
                .get_path(&["features", feat])
                .and_then(|v| v.as_bool())
                .unwrap_or(default_val);
            let description = match feat {
                "gaming" => "Steam, Proton/Wine ntsync module, 32-bit drivers, and gaming sysctls",
                "containers" => "Podman rootless/rootful container engine with Docker CLI compatibility",
                "flatpak" => "Flatpak sandboxed desktop application store and XDG desktop portals",
                "printing" => "CUPS printing daemon with Gutenprint drivers and persistent spools",
                "bluetooth" => "BlueZ Bluetooth stack with persistent paired devices",
                "shell" => "Curated Zsh & Bash environment ergonomics and aliases",
                _ => "",
            };
            FeatureStatus {
                name: feat,
                enabled,
                description,
            }
        })
        .collect()
}

pub fn set_feature(cfg: &AppConfig, name: &str, enable: bool) -> Result<SaveOutcome, StateError> {
    if !FEATURES.contains(&name) {
        return Err(StateError::InvalidInput(format!(
            "unknown feature '{}'. Valid features: {}",
            name,
            FEATURES.join(", ")
        )));
    }
    mutate_manifest(
        cfg,
        &format!(
            "Feature '{}' {}",
            name,
            if enable { "enabled" } else { "disabled" }
        ),
        |doc| {
            doc.set_path(&["features", name], JsonValue::Bool(enable));
            Ok(())
        },
    )
}

// ── Profiles ────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct ProfileDetail {
    pub id: &'static str,
    pub title: &'static str,
    pub scheduler: &'static str,
    pub summary: &'static str,
    pub active: bool,
}

pub fn list_profiles(doc: &JsonValue) -> Vec<ProfileDetail> {
    let active = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop");
    profiles()
        .iter()
        .map(|&id| {
            let (title, scheduler, summary) = match id {
                "desktop" => (
                    "Desktop",
                    "scx_bpfland (Auto)",
                    "Low-latency interactive desktop with performance power governor.",
                ),
                "laptop" => (
                    "Laptop",
                    "scx_lavd (PowerSave)",
                    "Adaptive AC/battery switching, balanced thermals, and Wi-Fi power saving.",
                ),
                "gaming" => (
                    "Gaming",
                    "scx_cake (Auto)",
                    "Frame-paced gaming, Steam/Gamescope, ntsync, and high vm.max_map_count.",
                ),
                "workstation" => (
                    "Workstation",
                    "scx_bpfland (Auto)",
                    "High-throughput compute, containers, and developer persistence.",
                ),
                "server" => (
                    "Server (Headless)",
                    "Kernel EEVDF",
                    "Headless server footprint without KDE Plasma 6 desktop overhead.",
                ),
                "powersave" => (
                    "Powersave",
                    "Kernel EEVDF",
                    "Maximum battery longevity and power-saver policy.",
                ),
                _ => (id, "auto", ""),
            };
            ProfileDetail {
                id,
                title,
                scheduler,
                summary,
                active: id == active,
            }
        })
        .collect()
}

pub fn set_profile(cfg: &AppConfig, target: &str) -> Result<SaveOutcome, StateError> {
    if !profiles().contains(&target) {
        return Err(StateError::InvalidInput(format!(
            "invalid profile '{}'. Expected one of: {}",
            target,
            profiles().join(", ")
        )));
    }
    mutate_manifest(
        cfg,
        &format!("System profile switched to '{}'", target),
        |doc| {
            doc.set("profile", JsonValue::String(target.to_string()));
            Ok(())
        },
    )
}

pub fn set_performance_tuning(
    cfg: &AppConfig,
    tuning: bool,
    scheduler: &str,
    shader_cache_max_gib: i64,
) -> Result<SaveOutcome, StateError> {
    if !schedulers().contains(&scheduler) {
        return Err(StateError::InvalidInput(format!(
            "invalid scheduler '{}'. Expected one of: {}",
            scheduler,
            schedulers().join(", ")
        )));
    }
    if !(1..=64).contains(&shader_cache_max_gib) {
        return Err(StateError::InvalidInput(
            "shaderCacheMaxGiB must be between 1 and 64".into(),
        ));
    }
    mutate_manifest(
        cfg,
        &format!(
            "Updated performance tuning (tuning={}, scheduler={}, shaderCacheMaxGiB={})",
            tuning, scheduler, shader_cache_max_gib
        ),
        |doc| {
            doc.set_path(&["performance", "tuning"], JsonValue::Bool(tuning));
            doc.set_path(
                &["performance", "scheduler"],
                JsonValue::String(scheduler.to_string()),
            );
            doc.set_path(
                &["performance", "shaderCacheMaxGiB"],
                JsonValue::Number(shader_cache_max_gib as f64),
            );
            Ok(())
        },
    )
}

// ── Security & OpenSSH ──────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct SecurityStatus {
    pub hardening: String,
    pub firewall: bool,
    pub ssh_enable: bool,
    pub password_authentication: bool,
    pub authorized_keys: Vec<String>,
}

pub fn get_security_status(doc: &JsonValue) -> SecurityStatus {
    let hardening = doc
        .get_path(&["security", "hardening"])
        .and_then(|v| v.as_str())
        .unwrap_or("standard")
        .to_string();
    let firewall = doc
        .get_path(&["security", "firewall"])
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let ssh_enable = doc
        .get_path(&["security", "ssh", "enable"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let password_authentication = doc
        .get_path(&["security", "ssh", "passwordAuthentication"])
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let authorized_keys = extract_string_list(doc, &["security", "ssh", "authorizedKeys"]);
    SecurityStatus {
        hardening,
        firewall,
        ssh_enable,
        password_authentication,
        authorized_keys,
    }
}

pub fn update_security_policy(
    cfg: &AppConfig,
    hardening: &str,
    firewall: bool,
    ssh_enable: bool,
    password_auth: bool,
) -> Result<SaveOutcome, StateError> {
    if !hardening_levels().contains(&hardening) {
        return Err(StateError::InvalidInput(format!(
            "invalid hardening tier '{}'. Expected: {}",
            hardening,
            hardening_levels().join(", ")
        )));
    }
    mutate_manifest(
        cfg,
        &format!(
            "Updated security policy (hardening={}, firewall={}, ssh={})",
            hardening, firewall, ssh_enable
        ),
        |doc| {
            doc.set_path(
                &["security", "hardening"],
                JsonValue::String(hardening.to_string()),
            );
            doc.set_path(&["security", "firewall"], JsonValue::Bool(firewall));
            doc.set_path(&["security", "ssh", "enable"], JsonValue::Bool(ssh_enable));
            doc.set_path(
                &["security", "ssh", "passwordAuthentication"],
                JsonValue::Bool(password_auth),
            );
            Ok(())
        },
    )
}

pub fn add_ssh_key(cfg: &AppConfig, raw_key: &str) -> Result<SaveOutcome, StateError> {
    let key = raw_key.trim();
    if !is_valid_ssh_key(key) {
        return Err(StateError::InvalidInput(
            "invalid OpenSSH public key format (expected ssh-ed25519, ssh-rsa, or ecdsa-sha2-* key)"
                .into(),
        ));
    }
    mutate_manifest(cfg, "Added SSH authorized public key", |doc| {
        let mut keys = extract_string_list(doc, &["security", "ssh", "authorizedKeys"]);
        if !keys.iter().any(|k| k == key) {
            keys.push(key.to_string());
        }
        doc.set_path(
            &["security", "ssh", "authorizedKeys"],
            JsonValue::Array(keys.into_iter().map(JsonValue::String).collect()),
        );
        Ok(())
    })
}

pub fn remove_ssh_key(cfg: &AppConfig, pattern: &str) -> Result<SaveOutcome, StateError> {
    let pat = pattern.trim();
    if pat.is_empty() {
        return Err(StateError::InvalidInput(
            "Specify a key or pattern to remove.".into(),
        ));
    }
    mutate_manifest(cfg, "Removed SSH authorized public key", |doc| {
        let keys: Vec<String> = extract_string_list(doc, &["security", "ssh", "authorizedKeys"])
            .into_iter()
            .filter(|k| k != pat && !k.contains(pat))
            .collect();
        doc.set_path(
            &["security", "ssh", "authorizedKeys"],
            JsonValue::Array(keys.into_iter().map(JsonValue::String).collect()),
        );
        Ok(())
    })
}

// ── Display & Wayland Monitors ──────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorConfig {
    pub output: String,
    pub mode: String,
    pub position: String,
    pub scale: String,
    pub vrr: String,
    pub rotation: String,
}

pub fn list_monitors(doc: &JsonValue) -> Vec<MonitorConfig> {
    doc.get_path(&["desktop", "monitors"])
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|m| MonitorConfig {
                    output: m
                        .get("output")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    mode: m
                        .get("mode")
                        .and_then(|v| v.as_str())
                        .unwrap_or("preferred")
                        .to_string(),
                    position: m
                        .get("position")
                        .and_then(|v| v.as_str())
                        .unwrap_or("auto")
                        .to_string(),
                    scale: m
                        .get("scale")
                        .and_then(|v| v.as_str())
                        .unwrap_or("1")
                        .to_string(),
                    vrr: m
                        .get("vrr")
                        .and_then(|v| v.as_str())
                        .unwrap_or("automatic")
                        .to_string(),
                    rotation: m
                        .get("rotation")
                        .and_then(|v| v.as_str())
                        .unwrap_or("normal")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn get_desktop_motion_profile(doc: &JsonValue) -> String {
    doc.get_path(&["desktop", "profile"])
        .and_then(|v| v.as_str())
        .unwrap_or("standard")
        .to_string()
}

pub fn set_desktop_motion_profile(
    cfg: &AppConfig,
    motion_profile: &str,
) -> Result<SaveOutcome, StateError> {
    if !DESKTOP_MOTION_PROFILES.contains(&motion_profile) {
        return Err(StateError::InvalidInput(format!(
            "invalid desktop motion profile '{}'. Expected one of: {}",
            motion_profile,
            DESKTOP_MOTION_PROFILES.join(", ")
        )));
    }
    mutate_manifest(
        cfg,
        &format!("Desktop motion profile set to '{}'", motion_profile),
        |doc| {
            doc.set_path(
                &["desktop", "profile"],
                JsonValue::String(motion_profile.to_string()),
            );
            Ok(())
        },
    )
}

pub fn set_monitor(cfg: &AppConfig, mon: MonitorConfig) -> Result<SaveOutcome, StateError> {
    let output_name = mon.output.trim().to_string();
    if output_name.is_empty() || output_name.contains(char::is_whitespace) {
        return Err(StateError::InvalidInput(
            "Monitor output connector must be non-empty without whitespace (e.g. DP-1, eDP-1)."
                .into(),
        ));
    }
    if !VRR_MODES.contains(&mon.vrr.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid VRR mode '{}'. Expected one of: {}",
            mon.vrr,
            VRR_MODES.join(", ")
        )));
    }
    if !ROTATIONS.contains(&mon.rotation.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid rotation '{}'. Expected one of: {}",
            mon.rotation,
            ROTATIONS.join(", ")
        )));
    }
    let mode = if mon.mode.trim().is_empty() {
        "preferred".to_string()
    } else {
        mon.mode.trim().to_string()
    };
    let pos = if mon.position.trim().is_empty() {
        "auto".to_string()
    } else {
        mon.position.trim().to_string()
    };
    let scale = if mon.scale.trim().is_empty() {
        "1".to_string()
    } else {
        mon.scale.trim().to_string()
    };

    let entry = JsonValue::Object(vec![
        ("output".into(), JsonValue::String(output_name.clone())),
        ("mode".into(), JsonValue::String(mode)),
        ("position".into(), JsonValue::String(pos)),
        ("scale".into(), JsonValue::String(scale)),
        ("vrr".into(), JsonValue::String(mon.vrr)),
        ("rotation".into(), JsonValue::String(mon.rotation)),
    ]);

    mutate_manifest(
        cfg,
        &format!("Configured monitor output '{}'", output_name),
        |doc| {
            let mut monitors: Vec<JsonValue> = doc
                .get_path(&["desktop", "monitors"])
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            monitors.retain(|m| m.get("output").and_then(|v| v.as_str()) != Some(output_name.as_str()));
            monitors.push(entry);
            doc.set_path(&["desktop", "monitors"], JsonValue::Array(monitors));
            Ok(())
        },
    )
}

pub fn remove_monitor(cfg: &AppConfig, output: &str) -> Result<SaveOutcome, StateError> {
    mutate_manifest(
        cfg,
        &format!("Removed declarative monitor override '{}'", output),
        |doc| {
            let mut monitors: Vec<JsonValue> = doc
                .get_path(&["desktop", "monitors"])
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            monitors.retain(|m| m.get("output").and_then(|v| v.as_str()) != Some(output));
            doc.set_path(&["desktop", "monitors"], JsonValue::Array(monitors));
            Ok(())
        },
    )
}

pub fn clear_monitors(cfg: &AppConfig) -> Result<SaveOutcome, StateError> {
    mutate_manifest(cfg, "Cleared all declarative monitor overrides", |doc| {
        doc.set_path(&["desktop", "monitors"], JsonValue::Array(Vec::new()));
        Ok(())
    })
}

// ── Setup, Hardware, Storage, Network, Performance & Raw Manifest Studio ────

#[derive(Clone, Debug)]
pub struct SystemSetupSpec {
    pub hostname: String,
    pub username: String,
    pub timezone: String,
    pub locale: String,
    pub keyboard_layout: String,
    pub keyboard_variant: String,
    pub keyboard_options: String,
    pub profile: String,
    pub palette: String,
    pub disk: String,
    pub encryption: bool,
    pub tmpfs_root_size: String,
    pub tmpfs_tmp_size: String,
    pub zram_percent: i64,
    pub zram_max_gib: i64,
    pub kernel: String,
    pub virtualization: String,
    pub fwupd: bool,
    pub nvidia_open: bool,
    pub gpus: Vec<String>,
    pub prime_intel: Option<String>,
    pub prime_amd: Option<String>,
    pub prime_nvidia: Option<String>,
    pub dns: String,
    pub tcp_bbr: bool,
    pub tcp_mtu_probing: bool,
    pub sqm_enable: bool,
    pub sqm_upload_mbit: i64,
    pub sqm_download_mbit: i64,
    pub sqm_rtt: String,
    pub qos_enable: bool,
    pub qos_dscp: String,
    pub qos_priority: i64,
    pub qos_udp_ports: Vec<String>,
    pub perf_tuning: bool,
    pub perf_scheduler: String,
    pub shader_cache_max_gib: i64,
}

pub fn extract_setup_spec(doc: &JsonValue) -> SystemSetupSpec {
    let opt_str = |p: &[&str]| -> Option<String> {
        doc.get_path(p)
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let profile = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop")
        .to_string();
    SystemSetupSpec {
        hostname: doc
            .get("hostname")
            .and_then(|v| v.as_str())
            .unwrap_or("strata")
            .to_string(),
        username: doc
            .get("username")
            .and_then(|v| v.as_str())
            .unwrap_or("user")
            .to_string(),
        timezone: doc
            .get("timezone")
            .and_then(|v| v.as_str())
            .unwrap_or("UTC")
            .to_string(),
        locale: doc
            .get("locale")
            .and_then(|v| v.as_str())
            .unwrap_or("en_US.UTF-8")
            .to_string(),
        keyboard_layout: doc
            .get_path(&["keyboard", "layout"])
            .and_then(|v| v.as_str())
            .unwrap_or("us")
            .to_string(),
        keyboard_variant: doc
            .get_path(&["keyboard", "variant"])
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        keyboard_options: doc
            .get_path(&["keyboard", "options"])
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        profile: profile.clone(),
        palette: doc
            .get_path(&["theme", "palette"])
            .and_then(|v| v.as_str())
            .unwrap_or("obsidian-cyan")
            .to_string(),
        disk: doc
            .get_path(&["storage", "disk"])
            .and_then(|v| v.as_str())
            .unwrap_or("/dev/vda")
            .to_string(),
        encryption: doc
            .get_path(&["storage", "encryption"])
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        tmpfs_root_size: doc
            .get_path(&["storage", "tmpfsRootSize"])
            .and_then(|v| v.as_str())
            .unwrap_or("25%")
            .to_string(),
        tmpfs_tmp_size: doc
            .get_path(&["storage", "tmpfsTmpSize"])
            .and_then(|v| v.as_str())
            .unwrap_or("25%")
            .to_string(),
        zram_percent: doc
            .get_path(&["storage", "zramPercent"])
            .and_then(|v| v.as_i64())
            .unwrap_or(100),
        zram_max_gib: doc
            .get_path(&["storage", "zramMaxGiB"])
            .and_then(|v| v.as_i64())
            .unwrap_or(8),
        kernel: doc
            .get_path(&["hardware", "kernel"])
            .and_then(|v| v.as_str())
            .unwrap_or("latest")
            .to_string(),
        virtualization: doc
            .get_path(&["hardware", "virtualization"])
            .and_then(|v| v.as_str())
            .unwrap_or("none")
            .to_string(),
        fwupd: doc
            .get_path(&["hardware", "fwupd"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        nvidia_open: doc
            .get_path(&["hardware", "nvidiaOpen"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        gpus: extract_string_list(doc, &["hardware", "gpu"]),
        prime_intel: opt_str(&["hardware", "prime", "intelBusId"]),
        prime_amd: opt_str(&["hardware", "prime", "amdgpuBusId"]),
        prime_nvidia: opt_str(&["hardware", "prime", "nvidiaBusId"]),
        dns: doc
            .get_path(&["network", "dns"])
            .and_then(|v| v.as_str())
            .unwrap_or("system")
            .to_string(),
        tcp_bbr: doc
            .get_path(&["network", "tcpBbr"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        tcp_mtu_probing: doc
            .get_path(&["network", "tcpMtuProbing"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        sqm_enable: doc
            .get_path(&["network", "sqm", "enable"])
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        sqm_upload_mbit: doc
            .get_path(&["network", "sqm", "uploadMbit"])
            .and_then(|v| v.as_i64())
            .unwrap_or(50),
        sqm_download_mbit: doc
            .get_path(&["network", "sqm", "downloadMbit"])
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
        sqm_rtt: doc
            .get_path(&["network", "sqm", "rtt"])
            .and_then(|v| v.as_str())
            .unwrap_or("50ms")
            .to_string(),
        qos_enable: doc
            .get_path(&["network", "qos", "enable"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        qos_dscp: doc
            .get_path(&["network", "qos", "dscp"])
            .and_then(|v| v.as_str())
            .unwrap_or("ef")
            .to_string(),
        qos_priority: doc
            .get_path(&["network", "qos", "priority"])
            .and_then(|v| v.as_i64())
            .unwrap_or(6),
        qos_udp_ports: {
            if doc.get_path(&["network", "qos", "udpPorts"]).is_some() {
                extract_string_list(doc, &["network", "qos", "udpPorts"])
            } else {
                vec![
                    "27015-27050".to_string(),
                    "3478".to_string(),
                    "4379-4380".to_string(),
                ]
            }
        },
        perf_tuning: doc
            .get_path(&["performance", "tuning"])
            .and_then(|v| v.as_bool())
            .unwrap_or(profile != "powersave"),
        perf_scheduler: doc
            .get_path(&["performance", "scheduler"])
            .and_then(|v| v.as_str())
            .unwrap_or("auto")
            .to_string(),
        shader_cache_max_gib: doc
            .get_path(&["performance", "shaderCacheMaxGiB"])
            .and_then(|v| v.as_i64())
            .unwrap_or(4),
    }
}

pub fn apply_setup_spec(cfg: &AppConfig, spec: &SystemSetupSpec) -> Result<SaveOutcome, StateError> {
    if !profiles().contains(&spec.profile.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid profile '{}'",
            spec.profile
        )));
    }
    if !palettes().contains(&spec.palette.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid palette '{}'",
            spec.palette
        )));
    }
    if !kernels().contains(&spec.kernel.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid kernel '{}'",
            spec.kernel
        )));
    }
    if !virt_types().contains(&spec.virtualization.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid virtualization '{}'",
            spec.virtualization
        )));
    }
    if !dns_modes().contains(&spec.dns.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid DNS mode '{}'",
            spec.dns
        )));
    }
    if !DSCP_MODES.contains(&spec.qos_dscp.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid DSCP class '{}'",
            spec.qos_dscp
        )));
    }
    if !schedulers().contains(&spec.perf_scheduler.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid scheduler '{}'",
            spec.perf_scheduler
        )));
    }
    if spec.tmpfs_root_size.trim().is_empty() || spec.tmpfs_tmp_size.trim().is_empty() {
        return Err(StateError::InvalidInput(
            "tmpfsRootSize and tmpfsTmpSize must not be empty".into(),
        ));
    }
    if !(10..=200).contains(&spec.zram_percent) {
        return Err(StateError::InvalidInput(
            "zramPercent must be between 10 and 200".into(),
        ));
    }
    if spec.zram_max_gib < 1 {
        return Err(StateError::InvalidInput(
            "zramMaxGiB must be positive".into(),
        ));
    }
    if !(1..=64).contains(&spec.shader_cache_max_gib) {
        return Err(StateError::InvalidInput(
            "shaderCacheMaxGiB must be between 1 and 64".into(),
        ));
    }
    if spec.sqm_upload_mbit < 1 {
        return Err(StateError::InvalidInput(
            "SQM upload bandwidth must be >= 1 Mbit/s".into(),
        ));
    }
    if spec.sqm_download_mbit < 0 {
        return Err(StateError::InvalidInput(
            "SQM download bandwidth must be >= 0 Mbit/s".into(),
        ));
    }
    if !(0..=7).contains(&spec.qos_priority) {
        return Err(StateError::InvalidInput(
            "QoS priority must be between 0 and 7".into(),
        ));
    }
    if !is_valid_rtt(spec.sqm_rtt.trim()) {
        return Err(StateError::InvalidInput(
            "SQM RTT must match '<integer>(us|ms|s)' (e.g. 50ms)".into(),
        ));
    }
    if (spec.qos_enable && spec.qos_udp_ports.is_empty())
        || !spec
            .qos_udp_ports
            .iter()
            .all(|p| is_valid_port_spec(p.trim()))
    {
        return Err(StateError::InvalidInput(
            "QoS UDP ports must be valid port numbers or ranges (and non-empty when QoS is enabled)".into(),
        ));
    }

    mutate_manifest_or_default(
        cfg,
        &format!(
            "Saved StrataOS system configuration to {}",
            cfg.manifest_path.value.display()
        ),
        |doc| {
            *doc = normalize_to_v2(doc);
            doc.set("schemaVersion", JsonValue::Number(2.0));
            doc.set("hostname", JsonValue::String(spec.hostname.trim().into()));
            doc.set("username", JsonValue::String(spec.username.trim().into()));
            doc.set("timezone", JsonValue::String(spec.timezone.trim().into()));
            doc.set("locale", JsonValue::String(spec.locale.trim().into()));
            doc.set("profile", JsonValue::String(spec.profile.clone()));

            doc.set_path(
                &["keyboard", "layout"],
                JsonValue::String(spec.keyboard_layout.trim().into()),
            );
            doc.set_path(
                &["keyboard", "variant"],
                JsonValue::String(spec.keyboard_variant.trim().into()),
            );
            doc.set_path(
                &["keyboard", "options"],
                JsonValue::String(spec.keyboard_options.trim().into()),
            );

            doc.set_path(&["theme", "palette"], JsonValue::String(spec.palette.clone()));

            doc.set_path(&["storage", "disk"], JsonValue::String(spec.disk.trim().into()));
            doc.set_path(&["storage", "encryption"], JsonValue::Bool(spec.encryption));
            doc.set_path(
                &["storage", "tmpfsRootSize"],
                JsonValue::String(spec.tmpfs_root_size.trim().into()),
            );
            doc.set_path(
                &["storage", "tmpfsTmpSize"],
                JsonValue::String(spec.tmpfs_tmp_size.trim().into()),
            );
            doc.set_path(
                &["storage", "zramPercent"],
                JsonValue::Number(spec.zram_percent as f64),
            );
            doc.set_path(
                &["storage", "zramMaxGiB"],
                JsonValue::Number(spec.zram_max_gib as f64),
            );

            doc.set_path(
                &["hardware", "gpu"],
                JsonValue::Array(
                    spec.gpus
                        .iter()
                        .map(|g| JsonValue::String(g.clone()))
                        .collect(),
                ),
            );
            doc.set_path(
                &["hardware", "nvidiaOpen"],
                JsonValue::Bool(spec.nvidia_open),
            );
            let to_opt_json = |o: &Option<String>| -> JsonValue {
                match o.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    Some(v) => JsonValue::String(v.to_string()),
                    None => JsonValue::Null,
                }
            };
            doc.set_path(
                &["hardware", "prime", "intelBusId"],
                to_opt_json(&spec.prime_intel),
            );
            doc.set_path(
                &["hardware", "prime", "amdgpuBusId"],
                to_opt_json(&spec.prime_amd),
            );
            doc.set_path(
                &["hardware", "prime", "nvidiaBusId"],
                to_opt_json(&spec.prime_nvidia),
            );
            doc.set_path(
                &["hardware", "virtualization"],
                JsonValue::String(spec.virtualization.clone()),
            );
            doc.set_path(&["hardware", "kernel"], JsonValue::String(spec.kernel.clone()));
            doc.set_path(&["hardware", "fwupd"], JsonValue::Bool(spec.fwupd));

            doc.set_path(&["network", "dns"], JsonValue::String(spec.dns.clone()));
            doc.set_path(&["network", "tcpBbr"], JsonValue::Bool(spec.tcp_bbr));
            doc.set_path(
                &["network", "tcpMtuProbing"],
                JsonValue::Bool(spec.tcp_mtu_probing),
            );
            doc.set_path(&["network", "sqm", "enable"], JsonValue::Bool(spec.sqm_enable));
            doc.set_path(
                &["network", "sqm", "uploadMbit"],
                JsonValue::Number(spec.sqm_upload_mbit as f64),
            );
            doc.set_path(
                &["network", "sqm", "downloadMbit"],
                JsonValue::Number(spec.sqm_download_mbit as f64),
            );
            doc.set_path(
                &["network", "sqm", "rtt"],
                JsonValue::String(spec.sqm_rtt.trim().into()),
            );
            doc.set_path(&["network", "qos", "enable"], JsonValue::Bool(spec.qos_enable));
            doc.set_path(
                &["network", "qos", "dscp"],
                JsonValue::String(spec.qos_dscp.clone()),
            );
            doc.set_path(
                &["network", "qos", "priority"],
                JsonValue::Number(spec.qos_priority as f64),
            );
            doc.set_path(
                &["network", "qos", "udpPorts"],
                JsonValue::Array(
                    spec.qos_udp_ports
                        .iter()
                        .map(|s| JsonValue::String(s.trim().to_string()))
                        .collect(),
                ),
            );

            doc.set_path(&["performance", "tuning"], JsonValue::Bool(spec.perf_tuning));
            doc.set_path(
                &["performance", "scheduler"],
                JsonValue::String(spec.perf_scheduler.clone()),
            );
            doc.set_path(
                &["performance", "shaderCacheMaxGiB"],
                JsonValue::Number(spec.shader_cache_max_gib as f64),
            );
            Ok(())
        },
    )
}

pub fn import_manifest_from_file(
    cfg: &AppConfig,
    src_path: &Path,
) -> Result<SaveOutcome, StateError> {
    let raw = load_manifest(src_path).map_err(StateError::Io)?;
    let normalized = normalize_to_v2(&raw);
    save_manifest_atomic(
        cfg,
        &normalized,
        &format!(
            "Imported & normalized Schema v2 manifest from {}",
            src_path.display()
        ),
    )
}

pub fn save_raw_manifest_json(cfg: &AppConfig, raw_json: &str) -> Result<SaveOutcome, StateError> {
    let doc = JsonValue::parse(raw_json)
        .map_err(|e| StateError::InvalidInput(format!("JSON syntax error: {}", e)))?;
    save_manifest_atomic(cfg, &doc, "Validated and saved manifest.json")
}

pub fn restore_manifest_from_backup(cfg: &AppConfig) -> Result<SaveOutcome, StateError> {
    let bak_path = cfg.manifest_path.value.with_extension("json.bak");
    if !bak_path.exists() {
        return Err(StateError::Io(format!(
            "No backup manifest found at {}",
            bak_path.display()
        )));
    }
    let bak_doc = load_manifest(&bak_path).map_err(StateError::Io)?;
    save_manifest_atomic(
        cfg,
        &bak_doc,
        &format!("Restored manifest from {}", bak_path.display()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConfigOverrides;
    use std::collections::BTreeMap;
    use std::env;

    fn test_cfg(name: &str) -> (PathBuf, AppConfig) {
        let dir = env::temp_dir().join(format!("strata-state-test-{}-{}", name, std::process::id()));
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
        (dir, cfg)
    }

    #[test]
    fn test_packages_persist_features_profiles_ssh_monitors() {
        let (dir, cfg) = test_cfg("domains");

        // Packages: add, idempotent add, remove, invalid
        add_packages(&cfg, &["htop".into(), "ripgrep".into()]).unwrap();
        add_packages(&cfg, &["htop".into()]).unwrap();
        let doc = load_manifest(&cfg.manifest_path.value).unwrap();
        assert_eq!(list_packages(&doc), vec!["htop", "ripgrep"]);
        assert!(add_packages(&cfg, &["../bad".into()]).is_err());
        remove_packages(&cfg, &["htop".into()]).unwrap();
        let doc = load_manifest(&cfg.manifest_path.value).unwrap();
        assert_eq!(list_packages(&doc), vec!["ripgrep"]);

        // Persist: system + user + traversal rejection
        add_persist_path(
            &cfg,
            PersistScope::System,
            PersistKind::Directory,
            "/srv/containers",
        )
        .unwrap();
        add_persist_path(&cfg, PersistScope::User, PersistKind::Directory, "Work").unwrap();
        assert!(add_persist_path(
            &cfg,
            PersistScope::User,
            PersistKind::Directory,
            "../escape"
        )
        .is_err());
        let ps = get_persistence_status(&cfg, &load_manifest(&cfg.manifest_path.value).unwrap());
        assert_eq!(ps.system_directories, vec!["/srv/containers"]);
        assert_eq!(ps.user_directories, vec!["Work"]);

        // Features & profiles
        set_feature(&cfg, "gaming", true).unwrap();
        set_profile(&cfg, "laptop").unwrap();
        assert!(set_profile(&cfg, "bogus").is_err());

        // SSH & lockout guard
        let key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGb4f1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8s9t0 alice@strata";
        add_ssh_key(&cfg, key).unwrap();
        update_security_policy(&cfg, "strict", true, true, false).unwrap();
        assert!(matches!(
            remove_ssh_key(&cfg, "alice@strata"),
            Err(StateError::Validation(_))
        ));

        // Monitors
        set_monitor(
            &cfg,
            MonitorConfig {
                output: "DP-1".into(),
                mode: "2560x1440@165".into(),
                position: "0,0".into(),
                scale: "1.25".into(),
                vrr: "automatic".into(),
                rotation: "normal".into(),
            },
        )
        .unwrap();
        let mons = list_monitors(&load_manifest(&cfg.manifest_path.value).unwrap());
        assert_eq!(mons.len(), 1);
        assert_eq!(mons[0].output, "DP-1");
        clear_monitors(&cfg).unwrap();
        assert!(list_monitors(&load_manifest(&cfg.manifest_path.value).unwrap()).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_lock_contention_returns_locked_error() {
        let (dir, cfg) = test_cfg("lock");
        let _held = FileLock::acquire(&cfg.lock_file.value, true).unwrap();
        let res = add_packages(&cfg, &["jq".into()]);
        assert!(matches!(res, Err(StateError::Locked(_))));
        drop(_held);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_set_performance_tuning_preserves_sparse_manifest() {
        let dir = env::temp_dir().join(format!("strata-state-test-perf-{}", std::process::id()));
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
        let sparse = JsonValue::parse(
            r#"{
  "schemaVersion": 2,
  "hostname": "strata",
  "username": "user",
  "profile": "gaming",
  "storage": { "disk": "/dev/nvme0n1" }
}"#,
        )
        .unwrap();
        save_manifest_atomic(&cfg, &sparse, "seed sparse").unwrap();

        set_performance_tuning(&cfg, true, "scx_bpfland", 8).unwrap();
        let updated = load_manifest(&cfg.manifest_path.value).unwrap();
        assert_eq!(
            updated.get_path(&["performance", "tuning"]).and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(
            updated.get_path(&["performance", "scheduler"]).and_then(|v| v.as_str()),
            Some("scx_bpfland")
        );
        assert_eq!(
            updated
                .get_path(&["performance", "shaderCacheMaxGiB"])
                .and_then(|v| v.as_i64()),
            Some(8)
        );
        assert!(updated.get("network").is_none());
        assert!(updated.get("hardware").is_none());
        assert!(updated.get("keyboard").is_none());

        assert!(matches!(
            set_performance_tuning(&cfg, true, "bogus_sched", 4),
            Err(StateError::InvalidInput(_))
        ));
        assert!(matches!(
            set_performance_tuning(&cfg, true, "scx_lavd", 0),
            Err(StateError::InvalidInput(_))
        ));
        assert!(matches!(
            set_performance_tuning(&cfg, true, "scx_lavd", 65),
            Err(StateError::InvalidInput(_))
        ));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_extract_setup_spec_powersave_perf_tuning_default() {
        let powersave_doc = JsonValue::parse(
            r#"{
  "schemaVersion": 2,
  "profile": "powersave",
  "storage": { "disk": "/dev/vda" }
}"#,
        )
        .unwrap();
        assert!(!extract_setup_spec(&powersave_doc).perf_tuning);

        let desktop_doc = JsonValue::parse(
            r#"{
  "schemaVersion": 2,
  "profile": "desktop",
  "storage": { "disk": "/dev/vda" }
}"#,
        )
        .unwrap();
        assert!(extract_setup_spec(&desktop_doc).perf_tuning);
    }

    #[test]
    fn test_setup_spec_preserves_empty_udp_ports_and_validates_sqm_and_tmpfs() {
        let doc = JsonValue::parse(
            r#"{
  "schemaVersion": 2,
  "storage": { "disk": "/dev/vda" },
  "network": { "qos": { "enable": false, "udpPorts": [] } }
}"#,
        )
        .unwrap();
        let spec = extract_setup_spec(&doc);
        assert!(spec.qos_udp_ports.is_empty());

        let (dir, cfg) = test_cfg("setup-bounds");
        let mut bad_up = spec.clone();
        bad_up.sqm_upload_mbit = 0;
        assert!(matches!(
            apply_setup_spec(&cfg, &bad_up),
            Err(StateError::InvalidInput(_))
        ));

        let mut bad_down = spec.clone();
        bad_down.sqm_download_mbit = -5;
        assert!(matches!(
            apply_setup_spec(&cfg, &bad_down),
            Err(StateError::InvalidInput(_))
        ));

        let mut bad_tmpfs = spec;
        bad_tmpfs.tmpfs_root_size = "   ".into();
        assert!(matches!(
            apply_setup_spec(&cfg, &bad_tmpfs),
            Err(StateError::InvalidInput(_))
        ));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_add_persist_path_rejects_kind_mismatch_and_opposite_conflict() {
        let (dir, cfg) = test_cfg("persist-kind");
        let user_persist = cfg.persist_root.value.join("homes/user");
        fs::create_dir_all(user_persist.join("MyFolder")).unwrap();
        fs::write(user_persist.join(".test-gtkrc"), b"gtk-theme-name=\"Breeze-Dark\"\n").unwrap();
        let sys_persist = cfg.persist_root.value.join("etc");
        fs::create_dir_all(&sys_persist).unwrap();
        fs::write(sys_persist.join("test-token"), b"abc\n").unwrap();

        // 1. Reject adding an existing regular file as a Directory
        assert!(matches!(
            add_persist_path(&cfg, PersistScope::User, PersistKind::Directory, ".test-gtkrc"),
            Err(StateError::InvalidInput(_))
        ));
        assert!(matches!(
            add_persist_path(&cfg, PersistScope::System, PersistKind::Directory, "/etc/test-token"),
            Err(StateError::InvalidInput(_))
        ));

        // 2. Reject adding an existing directory as a File
        assert!(matches!(
            add_persist_path(&cfg, PersistScope::User, PersistKind::File, "MyFolder"),
            Err(StateError::InvalidInput(_))
        ));

        // 3. Adding with matching kind succeeds, and adding same path to opposite list is rejected
        add_persist_path(&cfg, PersistScope::User, PersistKind::File, ".test-gtkrc").unwrap();
        assert!(matches!(
            add_persist_path(&cfg, PersistScope::User, PersistKind::Directory, ".test-gtkrc"),
            Err(StateError::InvalidInput(_))
        ));

        add_persist_path(&cfg, PersistScope::User, PersistKind::Directory, "MyFolder").unwrap();
        assert!(matches!(
            add_persist_path(&cfg, PersistScope::User, PersistKind::File, "MyFolder"),
            Err(StateError::InvalidInput(_))
        ));

        // 4. Reject conflict against built-in /etc/strata/persistence.json ledger
        let ledger_path = dir.join("persistence.json");
        fs::write(
            &ledger_path,
            r#"{
              "systemDirectories": ["/etc/nixos"],
              "systemFiles": ["/etc/machine-id"],
              "userDirectories": [".config"],
              "userFiles": [".zshrc"]
            }"#,
        )
        .unwrap();
        std::env::set_var("STRATA_PERSISTENCE_JSON", &ledger_path);
        assert!(matches!(
            add_persist_path(&cfg, PersistScope::User, PersistKind::File, ".config"),
            Err(StateError::InvalidInput(_))
        ));
        assert!(matches!(
            add_persist_path(&cfg, PersistScope::System, PersistKind::Directory, "/etc/machine-id"),
            Err(StateError::InvalidInput(_))
        ));
        std::env::remove_var("STRATA_PERSISTENCE_JSON");

        let _ = fs::remove_dir_all(&dir);
    }
}
