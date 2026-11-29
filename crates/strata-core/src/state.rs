//! Transactional Declarative State Mutation Engine
//! (`pkg`, `persist`, `feature`, `profile`, `ssh`, `display`, `setup`, raw JSON).

use crate::config::AppConfig;
use crate::contract::{
    audio_profiles, dns_modes, dns_over_tls_modes, dnssec_modes, editions, features,
    hardening_levels, kernels, palettes, persistence_presets, profiles, recovery_schedules,
    schedulers, virt_types,
};
use crate::json::JsonValue;
use crate::lock::{
    is_permission_denied, is_root, is_writable_path, run_priv_op, sha256_hex, FileLock,
};
use crate::schema::{
    is_valid_pkg_attr, is_valid_port_spec, is_valid_rtt, is_valid_ssh_key,
    is_valid_system_persist_path, is_valid_user_persist_path, is_valid_username, normalize_to_v2,
    validate_manifest, DESKTOP_MOTION_PROFILES, DSCP_MODES, ROTATIONS, VRR_MODES,
};
use std::collections::BTreeSet;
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
                write!(
                    f,
                    "Manifest validation failed:\n  - {}",
                    errs.join("\n  - ")
                )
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

pub fn origin_manifest_template() -> JsonValue {
    let origin = include_str!(env!("STRATA_MANIFEST_ORIGIN_JSON"));
    JsonValue::parse(origin).unwrap_or_else(|_| default_manifest_template())
}

pub fn load_or_default_manifest(cfg: &AppConfig) -> JsonValue {
    load_manifest(&cfg.manifest_path.value).unwrap_or_else(|_| {
        if std::env::var("STRATA_EDITION").as_deref() == Ok("standard") {
            default_manifest_template()
        } else {
            origin_manifest_template()
        }
    })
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
        let _lock =
            FileLock::acquire_strict(&cfg.lock_file.value, true).map_err(StateError::Locked)?;
        let mut doc = load_doc()?;
        mutate_fn(&mut doc)?;
        if let Err(errs) = validate_manifest(&doc) {
            return Err(StateError::Validation(errs));
        }
        let pretty = format!("{}\n", doc.to_string_pretty());
        let backup_path = atomic_write_manifest_file(target, pretty.as_bytes())
            .map_err(|e| StateError::Io(format!("failed to write {}: {}", target.display(), e)))?;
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
        let _lock =
            FileLock::acquire_strict(&cfg.lock_file.value, true).map_err(StateError::Locked)?;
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
                format!(
                    "refusing to write manifest through symlink {}",
                    target.display()
                ),
            ));
        }
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }

    let backup_path = if target.exists() {
        let bak = target.with_extension("json.bak");
        let wrote_bak = fs::read(target).ok().and_then(|old_bytes| {
            OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o644)
                .custom_flags(crate::lock::O_NOFOLLOW_FLAG)
                .open(&bak)
                .and_then(|mut f| {
                    f.write_all(&old_bytes)?;
                    f.sync_all()
                })
                .ok()
        });
        if wrote_bak.is_some() {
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

pub fn initialize_origin_manifest(cfg: &AppConfig) -> Result<SaveOutcome, StateError> {
    let doc = origin_manifest_template();
    save_manifest_atomic(
        cfg,
        &doc,
        &format!(
            "Initialized StrataOS Origin manifest at {}",
            cfg.manifest_path.value.display()
        ),
    )
}

// ── StrataOS Origin Edition & Privacy Posture ────────────────────────────────

pub fn get_edition(doc: &JsonValue) -> String {
    if let Some(ed) = doc.get("edition").and_then(|v| v.as_str()) {
        if editions().contains(&ed) {
            return ed.to_string();
        }
    }
    if let Ok(raw) = fs::read_to_string("/etc/strata/edition") {
        let trimmed = raw.trim();
        if editions().contains(&trimmed) {
            return trimmed.to_string();
        }
    }
    if let Ok(env_ed) = std::env::var("STRATA_EDITION") {
        let trimmed = env_ed.trim();
        if editions().contains(&trimmed) {
            return trimmed.to_string();
        }
    }
    "standard".to_string()
}

pub fn set_edition(
    cfg: &AppConfig,
    edition: &str,
    apply_recommended_defaults: bool,
) -> Result<SaveOutcome, StateError> {
    let ed = edition.trim();
    if !editions().contains(&ed) {
        return Err(StateError::InvalidInput(format!(
            "Invalid edition '{}'. Expected one of: {}",
            ed,
            editions().join(", ")
        )));
    }
    let msg = if apply_recommended_defaults {
        format!(
            "Switched system edition to '{}' with recommended {} posture (rebuild to activate).",
            ed,
            if ed == "origin" {
                "Origin privacy & focus"
            } else {
                "Standard workstation"
            }
        )
    } else {
        format!("Set strata.edition = '{}' (rebuild to activate).", ed)
    };
    mutate_manifest_or_default(cfg, &msg, |doc| {
        doc.set("edition", JsonValue::String(ed.to_string()));
        if apply_recommended_defaults {
            if ed == "origin" {
                let cur_pal = doc
                    .get_path(&["theme", "palette"])
                    .and_then(|v| v.as_str())
                    .unwrap_or("obsidian-cyan");
                if cur_pal == "obsidian-cyan" {
                    doc.set_path(
                        &["theme", "palette"],
                        JsonValue::String("origin-stone".into()),
                    );
                }
                doc.set_path(
                    &["persistence", "preset"],
                    JsonValue::String("minimal".into()),
                );
                doc.set_path(&["network", "dns"], JsonValue::String("quad9".into()));
                doc.set_path(
                    &["network", "dnsOverTls"],
                    JsonValue::String("strict".into()),
                );
                doc.set_path(&["network", "dnssec"], JsonValue::String("strict".into()));
                doc.set_path(&["network", "macRandomization"], JsonValue::Bool(true));
                doc.set_path(&["network", "nts"], JsonValue::Bool(true));
                doc.set_path(&["network", "mdns"], JsonValue::Bool(false));
                doc.set_path(&["network", "watchdog"], JsonValue::Bool(false));
                doc.set_path(&["security", "firewall"], JsonValue::Bool(true));
                doc.set_path(&["security", "apparmor"], JsonValue::Bool(true));
                doc.set_path(&["security", "integrityMonitor"], JsonValue::Bool(false));
                doc.set_path(&["security", "runtimeAudit"], JsonValue::Bool(false));
                doc.set_path(&["selfHeal", "enable"], JsonValue::Bool(false));
                doc.set_path(&["resilience", "enable"], JsonValue::Bool(false));
                doc.set_path(&["orchestration", "enable"], JsonValue::Bool(true));
                doc.set_path(&["recovery", "enable"], JsonValue::Bool(true));
                doc.set_path(&["recovery", "preRebuildSnapshot"], JsonValue::Bool(true));
                doc.set_path(&["features", "flatpak"], JsonValue::Bool(false));
                doc.set_path(&["desktop", "kdeConnect"], JsonValue::Bool(false));
            } else {
                doc.set_path(
                    &["persistence", "preset"],
                    JsonValue::String("workstation".into()),
                );
                doc.set_path(&["selfHeal", "enable"], JsonValue::Bool(true));
                doc.set_path(&["resilience", "enable"], JsonValue::Bool(true));
                doc.set_path(&["features", "flatpak"], JsonValue::Bool(true));
            }
        }
        Ok(())
    })
}

#[derive(Clone, Debug)]
pub struct OriginPosturePillar {
    pub label: &'static str,
    pub active: bool,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct OriginPostureSummary {
    pub edition: String,
    pub pillars: Vec<OriginPosturePillar>,
    pub active_count: usize,
    pub total_count: usize,
}

pub fn evaluate_origin_posture(doc: &JsonValue) -> OriginPostureSummary {
    let edition = get_edition(doc);
    let is_origin = edition == "origin";

    let dns = doc
        .get_path(&["network", "dns"])
        .and_then(|v| v.as_str())
        .unwrap_or(if is_origin { "quad9" } else { "system" });
    let dot = doc
        .get_path(&["network", "dnsOverTls"])
        .and_then(|v| v.as_str())
        .unwrap_or(if is_origin { "strict" } else { "opportunistic" });
    let dnssec = doc
        .get_path(&["network", "dnssec"])
        .and_then(|v| v.as_str())
        .unwrap_or(if is_origin { "strict" } else { "allow-downgrade" });
    let firewall = doc
        .get_path(&["security", "firewall"])
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let apparmor = doc
        .get_path(&["security", "apparmor"])
        .and_then(|v| v.as_bool())
        .unwrap_or(is_origin);
    let mac_rand = doc
        .get_path(&["network", "macRandomization"])
        .and_then(|v| v.as_bool())
        .unwrap_or(is_origin);
    let nts = doc
        .get_path(&["network", "nts"])
        .and_then(|v| v.as_bool())
        .unwrap_or(is_origin);
    let quiet_bg = !doc
        .get_path(&["selfHeal", "enable"])
        .and_then(|v| v.as_bool())
        .unwrap_or(!is_origin);
    let persist_preset = doc
        .get_path(&["persistence", "preset"])
        .and_then(|v| v.as_str())
        .unwrap_or(if is_origin { "minimal" } else { "workstation" });
    let recovery = doc
        .get_path(&["recovery", "enable"])
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let encryption = doc
        .get_path(&["storage", "encryption"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let encrypted_dns = dot != "off" && dns != "system";
    let pillars = vec![
        OriginPosturePillar {
            label: "Ephemeral Root",
            active: true,
            detail: format!("tmpfs / · {} /persist preset", persist_preset),
        },
        OriginPosturePillar {
            label: "Encrypted DNS",
            active: encrypted_dns,
            detail: format!("{} · DoT {} · DNSSEC {}", dns, dot, dnssec),
        },
        OriginPosturePillar {
            label: "Host Isolation",
            active: firewall && apparmor,
            detail: format!(
                "Firewall {} · AppArmor {}",
                if firewall { "on" } else { "off" },
                if apparmor { "on" } else { "off" }
            ),
        },
        OriginPosturePillar {
            label: "Network Privacy",
            active: mac_rand && nts,
            detail: format!(
                "MAC rand {} · NTS clock {}",
                if mac_rand { "on" } else { "off" },
                if nts { "on" } else { "off" }
            ),
        },
        OriginPosturePillar {
            label: "Quiet Runtime",
            active: quiet_bg,
            detail: if quiet_bg {
                "Zero periodic polling timers".into()
            } else {
                "Autonomous strata-watch active".into()
            },
        },
        OriginPosturePillar {
            label: "Reversible Storage",
            active: recovery,
            detail: format!(
                "Btrfs snapshots {} · LUKS2 {}",
                if recovery { "on" } else { "off" },
                if encryption { "on" } else { "off" }
            ),
        },
    ];
    let active_count = pillars.iter().filter(|p| p.active).count();
    let total_count = pillars.len();
    OriginPostureSummary {
        edition,
        pillars,
        active_count,
        total_count,
    }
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

/// Parses free-form package input (whitespace, comma, or semicolon separated,
/// ignoring `#` line comments) into deduplicated tokens in first-seen order.
pub fn parse_package_input(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let code = line.split('#').next().unwrap_or("");
        for tok in code.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
            let trimmed = tok.trim();
            if !trimmed.is_empty() && !out.iter().any(|existing: &String| existing == trimmed) {
                out.push(trimmed.to_string());
            }
        }
    }
    out
}

/// Parses either a newline/whitespace/comma-separated text package list or a JSON
/// file (array of strings or manifest object with `"extraPackages"`), validating
/// every attribute name with [`is_valid_pkg_attr`].
pub fn parse_package_list_file(content: &str) -> Result<Vec<String>, StateError> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(StateError::InvalidInput(
            "Package list file contains no package attributes.".into(),
        ));
    }

    let raw_items: Vec<String> = if trimmed.starts_with('[') || trimmed.starts_with('{') {
        let doc = JsonValue::parse(trimmed)
            .map_err(|e| StateError::InvalidInput(format!("Invalid JSON package list: {}", e)))?;
        if let Some(arr) = doc.as_array() {
            let mut items = Vec::new();
            for val in arr {
                let s = val.as_str().ok_or_else(|| {
                    StateError::InvalidInput(
                        "JSON package array must contain only string attribute names.".into(),
                    )
                })?;
                let t = s.trim();
                if !t.is_empty() && !items.iter().any(|x: &String| x == t) {
                    items.push(t.to_string());
                }
            }
            items
        } else if let Some(arr) = doc.get("extraPackages").and_then(|v| v.as_array()) {
            let mut items = Vec::new();
            for val in arr {
                let s = val.as_str().ok_or_else(|| {
                    StateError::InvalidInput(
                        "Manifest \"extraPackages\" array must contain only strings.".into(),
                    )
                })?;
                let t = s.trim();
                if !t.is_empty() && !items.iter().any(|x: &String| x == t) {
                    items.push(t.to_string());
                }
            }
            items
        } else {
            return Err(StateError::InvalidInput(
                "JSON package file must be an array of package names or a manifest with \"extraPackages\"."
                    .into(),
            ));
        }
    } else {
        parse_package_input(content)
    };

    if raw_items.is_empty() {
        return Err(StateError::InvalidInput(
            "Package list contains no package attributes.".into(),
        ));
    }

    for pkg in &raw_items {
        if !is_valid_pkg_attr(pkg) {
            return Err(StateError::InvalidInput(format!(
                "invalid package attribute '{}': must contain only alphanumeric, '_', '-', '+', or '.' characters",
                pkg
            )));
        }
    }

    Ok(raw_items)
}

/// Formats declared package attributes deterministically (sorted & deduplicated)
/// as either a pretty JSON array or a `#`-commented newline-delimited `.txt` list.
pub fn format_package_list_export(pkgs: &[String], as_json: bool) -> String {
    let sorted: BTreeSet<String> = pkgs
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if as_json {
        let arr = JsonValue::Array(sorted.into_iter().map(JsonValue::String).collect());
        format!("{}\n", arr.to_string_pretty())
    } else {
        let mut out = String::from("# StrataOS declarative extraPackages export\n");
        for pkg in sorted {
            out.push_str(&pkg);
            out.push('\n');
        }
        out
    }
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
        if !cleaned.iter().any(|existing: &String| existing == pkg) {
            cleaned.push(pkg.to_string());
        }
    }
    if cleaned.is_empty() {
        return Err(StateError::InvalidInput(
            "Enter at least one valid Nix package attribute name.".into(),
        ));
    }

    let mut added = Vec::new();
    let mut already = 0usize;
    let mut out = mutate_manifest(
        cfg,
        &format!("Added package(s): {}", cleaned.join(", ")),
        |doc| {
            let mut list = list_packages(doc);
            for pkg in &cleaned {
                if !list.contains(pkg) {
                    list.push(pkg.clone());
                    added.push(pkg.clone());
                } else {
                    already += 1;
                }
            }
            let json_arr = JsonValue::Array(list.into_iter().map(JsonValue::String).collect());
            doc.set("extraPackages", json_arr);
            Ok(())
        },
    )?;

    let prefix = if out.dry_run {
        "[Simulation Mode] "
    } else {
        ""
    };
    if added.is_empty() && already > 0 {
        out.message = format!(
            "{}All {} specified package(s) are already declared in extraPackages.",
            prefix, already
        );
    } else if already > 0 {
        out.message = format!(
            "{}Added {} package(s): {} ({} already declared).",
            prefix,
            added.len(),
            added.join(", "),
            already
        );
    }
    Ok(out)
}

pub fn remove_packages(cfg: &AppConfig, pkgs: &[String]) -> Result<SaveOutcome, StateError> {
    if pkgs.is_empty() {
        return Err(StateError::InvalidInput(
            "Specify at least one package name to remove.".into(),
        ));
    }
    let cleaned: Vec<String> = pkgs
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if cleaned.is_empty() {
        return Err(StateError::InvalidInput(
            "Specify at least one package name to remove.".into(),
        ));
    }
    let mut removed_count = 0usize;
    let mut out = mutate_manifest(
        cfg,
        &format!("Removed package(s): {}", cleaned.join(", ")),
        |doc| {
            let existing = list_packages(doc);
            let list: Vec<String> = existing
                .into_iter()
                .filter(|s| {
                    let drop_item = cleaned.iter().any(|rm| rm == s);
                    if drop_item {
                        removed_count += 1;
                    }
                    !drop_item
                })
                .collect();
            let json_arr = JsonValue::Array(list.into_iter().map(JsonValue::String).collect());
            doc.set("extraPackages", json_arr);
            Ok(())
        },
    )?;
    let prefix = if out.dry_run {
        "[Simulation Mode] "
    } else {
        ""
    };
    if removed_count == 0 {
        out.message = format!(
            "{}No matching declared packages were found to remove.",
            prefix
        );
    } else if cleaned.len() > 3 {
        out.message = format!(
            "{}Removed {} package(s) from extraPackages.",
            prefix, removed_count
        );
    }
    Ok(out)
}

/// Removes every declared package from `strata.extraPackages`.
pub fn clear_packages(cfg: &AppConfig) -> Result<SaveOutcome, StateError> {
    let mut prev_count = 0usize;
    let mut out = mutate_manifest(cfg, "Cleared all declared extraPackages", |doc| {
        prev_count = list_packages(doc).len();
        doc.set("extraPackages", JsonValue::Array(Vec::new()));
        Ok(())
    })?;
    if prev_count > 0 {
        let prefix = if out.dry_run {
            "[Simulation Mode] "
        } else {
            ""
        };
        out.message = format!(
            "{}Cleared {} declared package(s) from extraPackages.",
            prefix, prev_count
        );
    }
    Ok(out)
}

/// Sorts and deduplicates `strata.extraPackages` alphabetically in `manifest.json`.
pub fn sort_packages(cfg: &AppConfig) -> Result<SaveOutcome, StateError> {
    let mut count = 0usize;
    let mut out = mutate_manifest(cfg, "Sorted extraPackages alphabetically", |doc| {
        let mut set = BTreeSet::new();
        for p in list_packages(doc) {
            if !p.trim().is_empty() {
                set.insert(p);
            }
        }
        count = set.len();
        let json_arr = JsonValue::Array(set.into_iter().map(JsonValue::String).collect());
        doc.set("extraPackages", json_arr);
        Ok(())
    })?;
    let prefix = if out.dry_run {
        "[Simulation Mode] "
    } else {
        ""
    };
    out.message = format!(
        "{}Sorted {} package(s) alphabetically in manifest.json.",
        prefix, count
    );
    Ok(out)
}

/// Imports package attributes from a `.txt` list, JSON array, or manifest JSON file into `extraPackages`.
pub fn import_packages_from_file(cfg: &AppConfig, path: &Path) -> Result<SaveOutcome, StateError> {
    let content = fs::read_to_string(path)
        .map_err(|e| StateError::Io(format!("failed to read {}: {}", path.display(), e)))?;
    let pkgs = parse_package_list_file(&content)?;
    let total = pkgs.len();
    let mut out = add_packages(cfg, &pkgs)?;
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("package list");
    out.message = format!("{} (from {}, {} parsed)", out.message, fname, total);
    Ok(out)
}

/// Exports declared `strata.extraPackages` to a `.txt` or `.json` file (sorted & deduplicated).
pub fn export_packages_to_file(cfg: &AppConfig, path: &Path) -> Result<String, String> {
    let doc = load_or_default_manifest(cfg);
    let pkgs = list_packages(&doc);
    let as_json = path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    let sorted: BTreeSet<String> = pkgs
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let count = sorted.len();
    let content = format_package_list_export(&pkgs, as_json);
    if cfg.dry_run.value {
        return Ok(format!(
            "[Simulation Mode] Would export {} package(s) to {}",
            count,
            path.display()
        ));
    }
    fs::write(path, content.as_bytes())
        .map_err(|e| format!("failed to write {}: {}", path.display(), e))?;
    Ok(format!(
        "Exported {} declared package(s) to {}",
        count,
        path.display()
    ))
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

pub fn get_persistence_status(cfg: &AppConfig, doc: &JsonValue) -> PersistenceStatus {
    let preset = doc
        .get_path(&["persistence", "preset"])
        .and_then(|v| v.as_str())
        .unwrap_or("workstation")
        .to_string();
    PersistenceStatus {
        preset,
        persist_root: cfg.persist_root.value.display().to_string(),
        system_directories: doc.get_string_list(&["persistence", "directories"]),
        system_files: doc.get_string_list(&["persistence", "files"]),
        user_directories: doc.get_string_list(&["persistence", "user", "directories"]),
        user_files: doc.get_string_list(&["persistence", "user", "files"]),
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
        if doc
            .get_string_list(&opposite_key_path)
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

        let mut list = doc.get_string_list(&key_path);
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

    mutate_manifest(cfg, &format!("Removed persistent path '{}'", path), |doc| {
        let mut list = doc.get_string_list(&key_path);
        list.retain(|x| x != path);
        doc.set_path(
            &key_path,
            JsonValue::Array(list.into_iter().map(JsonValue::String).collect()),
        );
        Ok(())
    })
}

// ── Features ────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct FeatureStatus {
    pub name: &'static str,
    pub enabled: bool,
    pub default_enabled: bool,
    pub is_override: bool,
    pub category: &'static str,
    pub description: &'static str,
    pub packages: &'static [&'static str],
    pub services: &'static [&'static str],
    pub persisted_paths: &'static [&'static str],
    pub notes: &'static str,
    pub requires_desktop: bool,
}

pub fn feature_default_for_profile(feat: &str, profile: &str) -> bool {
    match feat {
        "gaming" => profile == "gaming",
        "flatpak" | "bluetooth" | "shell" => true,
        _ => false,
    }
}

pub fn list_features(doc: &JsonValue) -> Vec<FeatureStatus> {
    let profile = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop");
    features()
        .iter()
        .map(|&feat| {
            let default_enabled = feature_default_for_profile(feat, profile);
            let explicit = doc.get_path(&["features", feat]).and_then(|v| v.as_bool());
            let enabled = explicit.unwrap_or(default_enabled);
            let is_override = explicit.is_some_and(|v| v != default_enabled);
            let (category, description, packages, services, persisted_paths, notes, requires_desktop) =
                match feat {
                    "gaming" => (
                        "Desktop & Media",
                        "Steam, Proton/Wine ntsync module, 32-bit drivers, and gaming sysctls",
                        &["steam", "gamescope"][..],
                        &["gamemode (recommended)"][..],
                        &["~/.local/share/Steam"][..],
                        "Enables ntsync kernel module, vm.max_map_count=2147483642, and Remote Play firewall ports.",
                        true,
                    ),
                    "containers" => (
                        "Dev & Compute",
                        "Podman rootless/rootful container engine with Docker CLI compatibility",
                        &["podman"][..],
                        &["podman.socket"][..],
                        &["/var/lib/containers", "/var/lib/docker"][..],
                        "Adds primary & extra users to the podman group with DNS-enabled default network.",
                        false,
                    ),
                    "virtualization" => (
                        "Dev & Compute",
                        "KVM/QEMU/libvirtd hypervisor with swtpm and virt-manager",
                        &["qemu_kvm", "virt-manager"][..],
                        &["libvirtd"][..],
                        &["/var/lib/libvirt"][..],
                        "Grants libvirtd & kvm group access; enables SPICE USB redirection when desktop is active.",
                        false,
                    ),
                    "flatpak" => (
                        "Desktop & Media",
                        "Flatpak sandboxed desktop application store and XDG desktop portals",
                        &["flatpak"][..],
                        &["xdg-desktop-portal"][..],
                        &["/var/lib/flatpak"][..],
                        "Requires desktop UI (KDE Plasma 6) for graphical portal integration.",
                        true,
                    ),
                    "printing" => (
                        "Hardware & Peripherals",
                        "CUPS printing daemon with Gutenprint drivers and persistent spools",
                        &["cups", "gutenprint"][..],
                        &["cups"][..],
                        &["/var/lib/cups", "/var/spool/cups"][..],
                        "Adds user to lp group and enables Avahi mDNS discovery by default.",
                        false,
                    ),
                    "scanning" => (
                        "Hardware & Peripherals",
                        "SANE + AirScan document scanning subsystem and Skanpage",
                        &["sane-airscan", "kdePackages.skanpage"][..],
                        &["saned", "udev-rules"][..],
                        &[][..],
                        "Adds user to scanner & lp groups and enables Avahi mDNS discovery by default.",
                        false,
                    ),
                    "bluetooth" => (
                        "Hardware & Peripherals",
                        "BlueZ Bluetooth stack with WirePlumber codecs and paired persistence",
                        &["bluez"][..],
                        &["bluetooth"][..],
                        &["/var/lib/bluetooth"][..],
                        "Enables Bluetooth audio codecs (AAC/LDAC/aptX) via PipeWire on desktop profiles.",
                        false,
                    ),
                    "shell" => (
                        "Dev & Compute",
                        "Curated Zsh & Bash environment ergonomics and aliases",
                        &["zsh"][..],
                        &[][..],
                        &["~/.zshrc", "~/.zsh_history"][..],
                        "Configures interactive aliases (ll, la, strata-app) in environment.shellAliases.",
                        false,
                    ),
                    "nixLd" => (
                        "Dev & Compute",
                        "programs.nix-ld dynamic linker shim for unpatched Linux ELF binaries",
                        &["nix-ld"][..],
                        &[][..],
                        &[][..],
                        "Provides glibc/zlib/zstd/openssl/libGL runtime libraries for prebuilt third-party binaries.",
                        false,
                    ),
                    _ => (
                        "Other",
                        "",
                        &[][..],
                        &[][..],
                        &[][..],
                        "",
                        false,
                    ),
                };
            FeatureStatus {
                name: feat,
                enabled,
                default_enabled,
                is_override,
                category,
                description,
                packages,
                services,
                persisted_paths,
                notes,
                requires_desktop,
            }
        })
        .collect()
}

pub fn set_feature(cfg: &AppConfig, name: &str, enable: bool) -> Result<SaveOutcome, StateError> {
    let valid = features();
    if !valid.contains(&name) {
        return Err(StateError::InvalidInput(format!(
            "unknown feature '{}'. Valid features: {}",
            name,
            valid.join(", ")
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

pub fn reset_feature_overrides(cfg: &AppConfig) -> Result<SaveOutcome, StateError> {
    mutate_manifest(
        cfg,
        "Reset all subsystem features to active profile defaults",
        |doc| {
            let profile = doc
                .get("profile")
                .and_then(|v| v.as_str())
                .unwrap_or("desktop")
                .to_string();
            for &feat in features() {
                let def = feature_default_for_profile(feat, &profile);
                doc.set_path(&["features", feat], JsonValue::Bool(def));
            }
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
    pub desktop_enabled: bool,
    pub power_policy: &'static str,
    pub default_audio: &'static str,
    pub default_mac_rand: bool,
    pub default_thermald: bool,
    pub default_irqbalance: bool,
    pub default_nix_iso: bool,
    pub default_gaming: bool,
    pub default_tuning: bool,
    pub recommended_persistence: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileComparisonItem {
    pub setting: &'static str,
    pub current: String,
    pub target: String,
    pub changed: bool,
}

pub fn profile_detail_for(id: &str, active_id: &str) -> ProfileDetail {
    let (title, scheduler, summary, recommended_persistence) = match id {
        "desktop" => (
            "Desktop",
            "scx_bpfland (Auto)",
            "Low-latency interactive desktop with performance power governor.",
            "workstation",
        ),
        "laptop" => (
            "Laptop",
            "scx_lavd (PowerSave)",
            "Adaptive AC/battery switching, balanced thermals, and Wi-Fi power saving.",
            "workstation",
        ),
        "gaming" => (
            "Gaming",
            "scx_cake (Auto)",
            "Frame-paced gaming, Steam/Gamescope, ntsync, and high vm.max_map_count.",
            "workstation",
        ),
        "workstation" => (
            "Workstation",
            "scx_bpfland (Auto)",
            "High-throughput compute, containers, and developer persistence.",
            "developer",
        ),
        "server" => (
            "Server (Headless)",
            "Kernel EEVDF",
            "Headless server footprint without KDE Plasma 6 desktop overhead.",
            "minimal",
        ),
        "powersave" => (
            "Powersave",
            "Kernel EEVDF",
            "Maximum battery longevity and power-saver policy.",
            "minimal",
        ),
        _ => ("Custom", "auto", "", "workstation"),
    };
    let leaked_id: &'static str = profiles()
        .iter()
        .copied()
        .find(|&p| p == id)
        .unwrap_or("desktop");
    let power_policy = match id {
        "powersave" => "power-saver",
        "laptop" | "server" => "balanced",
        _ => "performance",
    };
    ProfileDetail {
        id: leaked_id,
        title,
        scheduler,
        summary,
        active: id == active_id,
        desktop_enabled: id != "server",
        power_policy,
        default_audio: if id == "gaming" || id == "workstation" {
            "low-latency"
        } else {
            "balanced"
        },
        default_mac_rand: id == "laptop" || id == "powersave",
        default_thermald: id == "laptop" || id == "powersave",
        default_irqbalance: id == "workstation" || id == "server",
        default_nix_iso: id != "server",
        default_gaming: id == "gaming",
        default_tuning: id != "powersave",
        recommended_persistence,
    }
}

pub fn list_profiles(doc: &JsonValue) -> Vec<ProfileDetail> {
    let active = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop");
    profiles()
        .iter()
        .map(|&id| profile_detail_for(id, active))
        .collect()
}

pub fn compare_profiles(doc: &JsonValue, target_profile: &str) -> Vec<ProfileComparisonItem> {
    let current_id = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop");
    let cur = profile_detail_for(current_id, current_id);
    let tgt = profile_detail_for(target_profile, current_id);
    let yn = |b: bool| if b { "Enabled" } else { "Disabled" }.to_string();

    let rows = [
        (
            "Hardware Profile",
            cur.title.to_string(),
            tgt.title.to_string(),
        ),
        (
            "Desktop Environment",
            if cur.desktop_enabled {
                "KDE Plasma 6 Wayland".into()
            } else {
                "Headless (No GUI)".into()
            },
            if tgt.desktop_enabled {
                "KDE Plasma 6 Wayland".into()
            } else {
                "Headless (No GUI)".into()
            },
        ),
        (
            "sched_ext Scheduler",
            cur.scheduler.to_string(),
            tgt.scheduler.to_string(),
        ),
        (
            "Performance Tuning",
            yn(cur.default_tuning),
            yn(tgt.default_tuning),
        ),
        (
            "Power Profile",
            cur.power_policy.to_string(),
            tgt.power_policy.to_string(),
        ),
        (
            "PipeWire Audio",
            cur.default_audio.to_string(),
            tgt.default_audio.to_string(),
        ),
        (
            "Nix Daemon Isolation",
            yn(cur.default_nix_iso),
            yn(tgt.default_nix_iso),
        ),
        (
            "Wi-Fi MAC Randomization",
            yn(cur.default_mac_rand),
            yn(tgt.default_mac_rand),
        ),
        (
            "Intel Thermald",
            yn(cur.default_thermald),
            yn(tgt.default_thermald),
        ),
        (
            "IRQ Balance",
            yn(cur.default_irqbalance),
            yn(tgt.default_irqbalance),
        ),
        (
            "Default Gaming Feature",
            yn(cur.default_gaming),
            yn(tgt.default_gaming),
        ),
        (
            "Recommended Persistence",
            cur.recommended_persistence.to_string(),
            tgt.recommended_persistence.to_string(),
        ),
    ];

    rows.into_iter()
        .map(|(setting, current, target)| ProfileComparisonItem {
            changed: current != target,
            setting,
            current,
            target,
        })
        .collect()
}

pub fn export_profile_bundle_json(doc: &JsonValue) -> String {
    let mut bundle = JsonValue::Object(Vec::new());
    bundle.set("schemaVersion", JsonValue::Number(2.0));
    let profile = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop");
    bundle.set("profile", JsonValue::String(profile.to_string()));
    if let Some(f) = doc.get("features") {
        bundle.set("features", f.clone());
    }
    if let Some(p) = doc.get("performance") {
        bundle.set("performance", p.clone());
    }
    format!("{}\n", bundle.to_string_pretty())
}

pub fn export_profile_bundle_to_file(cfg: &AppConfig, path: &Path) -> Result<String, String> {
    let doc = load_or_default_manifest(cfg);
    let content = export_profile_bundle_json(&doc);
    if cfg.dry_run.value {
        return Ok(format!(
            "[Simulation Mode] Would export profile & feature preset to {}",
            path.display()
        ));
    }
    fs::write(path, content.as_bytes())
        .map_err(|e| format!("failed to write {}: {}", path.display(), e))?;
    Ok(format!(
        "Exported profile & feature preset to {}",
        path.display()
    ))
}

pub fn import_profile_bundle_from_file(
    cfg: &AppConfig,
    path: &Path,
) -> Result<SaveOutcome, StateError> {
    let raw = fs::read_to_string(path)
        .map_err(|e| StateError::Io(format!("failed to read {}: {}", path.display(), e)))?;
    let imported = JsonValue::parse(&raw)
        .map_err(|e| StateError::InvalidInput(format!("Invalid preset JSON: {}", e)))?;
    if !imported.is_object() {
        return Err(StateError::InvalidInput(
            "Preset root must be a JSON object.".into(),
        ));
    }
    if let Some(p) = imported.get("profile") {
        let Some(ps) = p.as_str() else {
            return Err(StateError::InvalidInput(
                "preset.profile must be a string.".into(),
            ));
        };
        if !profiles().contains(&ps) {
            return Err(StateError::InvalidInput(format!(
                "invalid profile '{}'. Expected one of: {}",
                ps,
                profiles().join(", ")
            )));
        }
    }
    if let Some(feat_obj) = imported.get("features") {
        let Some(entries) = feat_obj.as_object() else {
            return Err(StateError::InvalidInput(
                "preset.features must be an object.".into(),
            ));
        };
        for (k, v) in entries {
            if !features().contains(&k.as_str()) {
                return Err(StateError::InvalidInput(format!(
                    "unknown feature '{}' in preset",
                    k
                )));
            }
            if v.as_bool().is_none() {
                return Err(StateError::InvalidInput(format!(
                    "features.{} must be boolean",
                    k
                )));
            }
        }
    }
    if imported.get("profile").is_none()
        && imported.get("features").is_none()
        && imported.get("performance").is_none()
    {
        return Err(StateError::InvalidInput(
            "Preset must contain at least one of: profile, features, performance.".into(),
        ));
    }

    mutate_manifest(
        cfg,
        &format!("Imported profile & feature preset from {}", path.display()),
        |doc| {
            if let Some(ps) = imported.get("profile").and_then(|v| v.as_str()) {
                doc.set("profile", JsonValue::String(ps.to_string()));
            }
            if let Some(entries) = imported.get("features").and_then(|v| v.as_object()) {
                for (k, v) in entries {
                    if let Some(b) = v.as_bool() {
                        doc.set_path(&["features", k], JsonValue::Bool(b));
                    }
                }
            }
            if let Some(perf) = imported.get("performance") {
                if !perf.is_object() {
                    return Err(StateError::InvalidInput(
                        "preset.performance must be a JSON object.".into(),
                    ));
                }
                doc.set("performance", perf.clone());
            }
            Ok(())
        },
    )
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerformanceTuningSpec {
    pub tuning: bool,
    pub scheduler: String,
    pub shader_cache_max_gib: i64,
    pub nix_daemon_isolation: bool,
    pub gamemode: bool,
    pub thermald: bool,
    pub irqbalance: bool,
    pub oomd_memory_pressure_limit: i64,
}

fn validate_core_perf(scheduler: &str, shader_cache_max_gib: i64) -> Result<(), StateError> {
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
    Ok(())
}

pub fn set_performance_tuning(
    cfg: &AppConfig,
    tuning: bool,
    scheduler: &str,
    shader_cache_max_gib: i64,
) -> Result<SaveOutcome, StateError> {
    validate_core_perf(scheduler, shader_cache_max_gib)?;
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

pub fn update_performance_policy(
    cfg: &AppConfig,
    spec: &PerformanceTuningSpec,
) -> Result<SaveOutcome, StateError> {
    validate_core_perf(&spec.scheduler, spec.shader_cache_max_gib)?;
    if !(50..=95).contains(&spec.oomd_memory_pressure_limit) {
        return Err(StateError::InvalidInput(
            "oomdMemoryPressureLimit must be between 50 and 95".into(),
        ));
    }
    mutate_manifest(
        cfg,
        &format!(
            "Updated performance policy (scheduler={}, nixDaemonIsolation={}, gamemode={}, oomd={}%)",
            spec.scheduler, spec.nix_daemon_isolation, spec.gamemode, spec.oomd_memory_pressure_limit
        ),
        |doc| {
            doc.set_path(&["performance", "tuning"], JsonValue::Bool(spec.tuning));
            doc.set_path(
                &["performance", "scheduler"],
                JsonValue::String(spec.scheduler.clone()),
            );
            doc.set_path(
                &["performance", "shaderCacheMaxGiB"],
                JsonValue::Number(spec.shader_cache_max_gib as f64),
            );
            doc.set_path(
                &["performance", "nixDaemonIsolation"],
                JsonValue::Bool(spec.nix_daemon_isolation),
            );
            doc.set_path(&["performance", "gamemode"], JsonValue::Bool(spec.gamemode));
            doc.set_path(&["performance", "thermald"], JsonValue::Bool(spec.thermald));
            doc.set_path(
                &["performance", "irqbalance"],
                JsonValue::Bool(spec.irqbalance),
            );
            doc.set_path(
                &["performance", "oomdMemoryPressureLimit"],
                JsonValue::Number(spec.oomd_memory_pressure_limit as f64),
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
    pub allowed_tcp_ports: Vec<String>,
    pub allowed_udp_ports: Vec<String>,
    pub apparmor: bool,
    pub usb_guard: bool,
    pub fido2: bool,
    pub auditd: bool,
    pub ssh_enable: bool,
    pub ssh_port: i64,
    pub password_authentication: bool,
    pub authorized_keys: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecurityPolicySpec {
    pub hardening: String,
    pub firewall: bool,
    pub allowed_tcp_ports: Vec<String>,
    pub allowed_udp_ports: Vec<String>,
    pub apparmor: bool,
    pub usb_guard: bool,
    pub fido2: bool,
    pub auditd: bool,
    pub ssh_enable: bool,
    pub ssh_port: i64,
    pub password_authentication: bool,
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
    let allowed_tcp_ports = doc.get_string_list(&["security", "allowedTcpPorts"]);
    let allowed_udp_ports = doc.get_string_list(&["security", "allowedUdpPorts"]);
    let apparmor = doc
        .get_path(&["security", "apparmor"])
        .and_then(|v| v.as_bool())
        .unwrap_or(hardening == "strict");
    let usb_guard = doc
        .get_path(&["security", "usbGuard"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let fido2 = doc
        .get_path(&["security", "fido2"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let auditd = doc
        .get_path(&["security", "auditd"])
        .and_then(|v| v.as_bool())
        .unwrap_or(hardening == "strict");
    let ssh_enable = doc
        .get_path(&["security", "ssh", "enable"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let ssh_port = doc
        .get_path(&["security", "ssh", "port"])
        .and_then(|v| v.as_i64())
        .unwrap_or(22);
    let password_authentication = doc
        .get_path(&["security", "ssh", "passwordAuthentication"])
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let authorized_keys = doc.get_string_list(&["security", "ssh", "authorizedKeys"]);
    SecurityStatus {
        hardening,
        firewall,
        allowed_tcp_ports,
        allowed_udp_ports,
        apparmor,
        usb_guard,
        fido2,
        auditd,
        ssh_enable,
        ssh_port,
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

pub fn update_security_spec(
    cfg: &AppConfig,
    spec: &SecurityPolicySpec,
) -> Result<SaveOutcome, StateError> {
    if !hardening_levels().contains(&spec.hardening.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid hardening tier '{}'. Expected: {}",
            spec.hardening,
            hardening_levels().join(", ")
        )));
    }
    if !(1..=65535).contains(&spec.ssh_port) {
        return Err(StateError::InvalidInput(
            "OpenSSH port must be an integer between 1 and 65535".into(),
        ));
    }
    for p in &spec.allowed_tcp_ports {
        if !is_valid_port_spec(p.trim()) {
            return Err(StateError::InvalidInput(format!(
                "invalid allowed TCP port/range '{}' (expected 1..65535 without leading zeros)",
                p
            )));
        }
    }
    for p in &spec.allowed_udp_ports {
        if !is_valid_port_spec(p.trim()) {
            return Err(StateError::InvalidInput(format!(
                "invalid allowed UDP port/range '{}' (expected 1..65535 without leading zeros)",
                p
            )));
        }
    }
    mutate_manifest(
        cfg,
        &format!(
            "Updated security policy (hardening={}, firewall={}, apparmor={}, usbGuard={}, fido2={}, auditd={}, ssh={}:{})",
            spec.hardening, spec.firewall, spec.apparmor, spec.usb_guard, spec.fido2, spec.auditd, spec.ssh_enable, spec.ssh_port
        ),
        |doc| {
            doc.set_path(
                &["security", "hardening"],
                JsonValue::String(spec.hardening.clone()),
            );
            doc.set_path(&["security", "firewall"], JsonValue::Bool(spec.firewall));
            doc.set_path(
                &["security", "allowedTcpPorts"],
                JsonValue::Array(
                    spec.allowed_tcp_ports
                        .iter()
                        .map(|s| JsonValue::String(s.trim().to_string()))
                        .collect(),
                ),
            );
            doc.set_path(
                &["security", "allowedUdpPorts"],
                JsonValue::Array(
                    spec.allowed_udp_ports
                        .iter()
                        .map(|s| JsonValue::String(s.trim().to_string()))
                        .collect(),
                ),
            );
            doc.set_path(&["security", "apparmor"], JsonValue::Bool(spec.apparmor));
            doc.set_path(&["security", "usbGuard"], JsonValue::Bool(spec.usb_guard));
            doc.set_path(&["security", "fido2"], JsonValue::Bool(spec.fido2));
            doc.set_path(&["security", "auditd"], JsonValue::Bool(spec.auditd));
            doc.set_path(&["security", "ssh", "enable"], JsonValue::Bool(spec.ssh_enable));
            doc.set_path(
                &["security", "ssh", "port"],
                JsonValue::Number(spec.ssh_port as f64),
            );
            doc.set_path(
                &["security", "ssh", "passwordAuthentication"],
                JsonValue::Bool(spec.password_authentication),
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
        let mut keys = doc.get_string_list(&["security", "ssh", "authorizedKeys"]);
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
        let keys: Vec<String> = doc
            .get_string_list(&["security", "ssh", "authorizedKeys"])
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
            monitors
                .retain(|m| m.get("output").and_then(|v| v.as_str()) != Some(output_name.as_str()));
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopDisplayPrefs {
    pub motion_profile: String,
    pub audio_profile: String,
    pub kde_connect: bool,
    pub night_light_enable: bool,
    pub night_light_temperature: i64,
}

pub fn get_desktop_prefs(doc: &JsonValue) -> DesktopDisplayPrefs {
    let profile = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop");
    let default_audio = if profile == "gaming" || profile == "workstation" {
        "low-latency"
    } else {
        "balanced"
    };
    DesktopDisplayPrefs {
        motion_profile: get_desktop_motion_profile(doc),
        audio_profile: doc
            .get_path(&["desktop", "audioProfile"])
            .and_then(|v| v.as_str())
            .unwrap_or(default_audio)
            .to_string(),
        kde_connect: doc
            .get_path(&["desktop", "kdeConnect"])
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        night_light_enable: doc
            .get_path(&["desktop", "nightLight", "enable"])
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        night_light_temperature: doc
            .get_path(&["desktop", "nightLight", "temperature"])
            .and_then(|v| v.as_i64())
            .unwrap_or(3500),
    }
}

pub fn update_desktop_prefs(
    cfg: &AppConfig,
    prefs: &DesktopDisplayPrefs,
) -> Result<SaveOutcome, StateError> {
    if !DESKTOP_MOTION_PROFILES.contains(&prefs.motion_profile.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid desktop motion profile '{}'. Expected one of: {}",
            prefs.motion_profile,
            DESKTOP_MOTION_PROFILES.join(", ")
        )));
    }
    let valid_audio = audio_profiles();
    if !valid_audio.contains(&prefs.audio_profile.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid audio profile '{}'. Expected one of: {}",
            prefs.audio_profile,
            valid_audio.join(", ")
        )));
    }
    if !(1500..=6500).contains(&prefs.night_light_temperature) {
        return Err(StateError::InvalidInput(
            "Night Light temperature must be between 1500 and 6500 Kelvin".into(),
        ));
    }
    mutate_manifest(
        cfg,
        &format!(
            "Updated desktop prefs (motion={}, audio={}, nightLight={}, kdeConnect={})",
            prefs.motion_profile, prefs.audio_profile, prefs.night_light_enable, prefs.kde_connect
        ),
        |doc| {
            doc.set_path(
                &["desktop", "profile"],
                JsonValue::String(prefs.motion_profile.clone()),
            );
            doc.set_path(
                &["desktop", "audioProfile"],
                JsonValue::String(prefs.audio_profile.clone()),
            );
            doc.set_path(
                &["desktop", "kdeConnect"],
                JsonValue::Bool(prefs.kde_connect),
            );
            doc.set_path(
                &["desktop", "nightLight", "enable"],
                JsonValue::Bool(prefs.night_light_enable),
            );
            doc.set_path(
                &["desktop", "nightLight", "temperature"],
                JsonValue::Number(prefs.night_light_temperature as f64),
            );
            Ok(())
        },
    )
}

// ── Automated Recovery Policy ───────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryPolicy {
    pub enable: bool,
    pub schedule: String,
    pub retention: i64,
    pub min_free_percent: i64,
    pub pre_rebuild_snapshot: bool,
    pub boot_health_check: bool,
}

pub fn get_recovery_policy(doc: &JsonValue) -> RecoveryPolicy {
    RecoveryPolicy {
        enable: doc
            .get_path(&["recovery", "enable"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        schedule: doc
            .get_path(&["recovery", "schedule"])
            .and_then(|v| v.as_str())
            .unwrap_or("daily")
            .to_string(),
        retention: doc
            .get_path(&["recovery", "retention"])
            .and_then(|v| v.as_i64())
            .unwrap_or(14),
        min_free_percent: doc
            .get_path(&["recovery", "minFreePercent"])
            .and_then(|v| v.as_i64())
            .unwrap_or(10),
        pre_rebuild_snapshot: doc
            .get_path(&["recovery", "preRebuildSnapshot"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        boot_health_check: doc
            .get_path(&["recovery", "bootHealthCheck"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
    }
}

pub fn update_recovery_policy(
    cfg: &AppConfig,
    policy: &RecoveryPolicy,
) -> Result<SaveOutcome, StateError> {
    let valid_sched = recovery_schedules();
    if !valid_sched.contains(&policy.schedule.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid recovery schedule '{}'. Expected one of: {}",
            policy.schedule,
            valid_sched.join(", ")
        )));
    }
    if !(1..=90).contains(&policy.retention) {
        return Err(StateError::InvalidInput(
            "recovery.retention must be between 1 and 90".into(),
        ));
    }
    if !(5..=50).contains(&policy.min_free_percent) {
        return Err(StateError::InvalidInput(
            "recovery.minFreePercent must be between 5 and 50".into(),
        ));
    }
    mutate_manifest(
        cfg,
        &format!(
            "Updated recovery snapshot policy (enable={}, schedule={}, retention={}, minFree={}%, preRebuild={}, bootGuard={})",
            policy.enable,
            policy.schedule,
            policy.retention,
            policy.min_free_percent,
            policy.pre_rebuild_snapshot,
            policy.boot_health_check
        ),
        |doc| {
            doc.set_path(&["recovery", "enable"], JsonValue::Bool(policy.enable));
            doc.set_path(
                &["recovery", "schedule"],
                JsonValue::String(policy.schedule.clone()),
            );
            doc.set_path(
                &["recovery", "retention"],
                JsonValue::Number(policy.retention as f64),
            );
            doc.set_path(
                &["recovery", "minFreePercent"],
                JsonValue::Number(policy.min_free_percent as f64),
            );
            doc.set_path(
                &["recovery", "preRebuildSnapshot"],
                JsonValue::Bool(policy.pre_rebuild_snapshot),
            );
            doc.set_path(
                &["recovery", "bootHealthCheck"],
                JsonValue::Bool(policy.boot_health_check),
            );
            Ok(())
        },
    )
}

// ── Autonomous Intelligence & Self-Healing Policy ───────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntelligencePolicy {
    pub self_heal_enable: bool,
    pub self_heal_mode: String,
    pub interval_secs: i64,
    pub cooldown_secs: i64,
    pub max_retries_per_hour: i64,
    pub storage_intelligence: bool,
    pub security_integrity_monitor: bool,
    pub performance_adaptive: bool,
    pub thermal_guard_c: i64,
    pub network_watchdog: bool,
}

pub fn get_intelligence_policy(doc: &JsonValue) -> IntelligencePolicy {
    let profile = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop");
    IntelligencePolicy {
        self_heal_enable: doc
            .get_path(&["selfHeal", "enable"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        self_heal_mode: doc
            .get_path(&["selfHeal", "mode"])
            .and_then(|v| v.as_str())
            .unwrap_or("safe")
            .to_string(),
        interval_secs: doc
            .get_path(&["selfHeal", "intervalSecs"])
            .and_then(|v| v.as_i64())
            .unwrap_or(60),
        cooldown_secs: doc
            .get_path(&["selfHeal", "cooldownSecs"])
            .and_then(|v| v.as_i64())
            .unwrap_or(300),
        max_retries_per_hour: doc
            .get_path(&["selfHeal", "maxRetriesPerHour"])
            .and_then(|v| v.as_i64())
            .unwrap_or(3),
        storage_intelligence: doc
            .get_path(&["storage", "intelligence"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        security_integrity_monitor: doc
            .get_path(&["security", "integrityMonitor"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        performance_adaptive: doc
            .get_path(&["performance", "adaptive"])
            .and_then(|v| v.as_bool())
            .unwrap_or(profile == "laptop" || profile == "workstation"),
        thermal_guard_c: doc
            .get_path(&["performance", "thermalGuardC"])
            .and_then(|v| v.as_i64())
            .unwrap_or(85),
        network_watchdog: doc
            .get_path(&["network", "watchdog"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
    }
}

pub fn update_intelligence_policy(
    cfg: &AppConfig,
    policy: &IntelligencePolicy,
) -> Result<SaveOutcome, StateError> {
    let modes = crate::contract::self_heal_modes();
    if !modes.contains(&policy.self_heal_mode.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid selfHeal.mode '{}' (expected: {})",
            policy.self_heal_mode,
            modes.join(", ")
        )));
    }
    if !(30..=3600).contains(&policy.interval_secs) {
        return Err(StateError::InvalidInput(
            "selfHeal.intervalSecs must be between 30 and 3600".into(),
        ));
    }
    if !(60..=3600).contains(&policy.cooldown_secs) {
        return Err(StateError::InvalidInput(
            "selfHeal.cooldownSecs must be between 60 and 3600".into(),
        ));
    }
    if !(1..=10).contains(&policy.max_retries_per_hour) {
        return Err(StateError::InvalidInput(
            "selfHeal.maxRetriesPerHour must be between 1 and 10".into(),
        ));
    }
    if !(65..=100).contains(&policy.thermal_guard_c) {
        return Err(StateError::InvalidInput(
            "performance.thermalGuardC must be between 65 and 100".into(),
        ));
    }
    mutate_manifest(
        cfg,
        &format!(
            "Updated autonomous intelligence & self-heal policy (enable={}, mode={}, interval={}s, adaptive={}, guard={}C)",
            policy.self_heal_enable,
            policy.self_heal_mode,
            policy.interval_secs,
            policy.performance_adaptive,
            policy.thermal_guard_c
        ),
        |doc| {
            doc.set_path(&["selfHeal", "enable"], JsonValue::Bool(policy.self_heal_enable));
            doc.set_path(
                &["selfHeal", "mode"],
                JsonValue::String(policy.self_heal_mode.clone()),
            );
            doc.set_path(
                &["selfHeal", "intervalSecs"],
                JsonValue::Number(policy.interval_secs as f64),
            );
            doc.set_path(
                &["selfHeal", "cooldownSecs"],
                JsonValue::Number(policy.cooldown_secs as f64),
            );
            doc.set_path(
                &["selfHeal", "maxRetriesPerHour"],
                JsonValue::Number(policy.max_retries_per_hour as f64),
            );
            doc.set_path(
                &["storage", "intelligence"],
                JsonValue::Bool(policy.storage_intelligence),
            );
            doc.set_path(
                &["security", "integrityMonitor"],
                JsonValue::Bool(policy.security_integrity_monitor),
            );
            doc.set_path(
                &["performance", "adaptive"],
                JsonValue::Bool(policy.performance_adaptive),
            );
            doc.set_path(
                &["performance", "thermalGuardC"],
                JsonValue::Number(policy.thermal_guard_c as f64),
            );
            doc.set_path(
                &["network", "watchdog"],
                JsonValue::Bool(policy.network_watchdog),
            );
            Ok(())
        },
    )
}

pub fn get_orchestration_policy(doc: &JsonValue) -> crate::autonomy::OrchestrationPolicy {
    crate::autonomy::OrchestrationPolicy {
        enable: doc
            .get_path(&["orchestration", "enable"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        background_cpu_weight: doc
            .get_path(&["orchestration", "backgroundCpuWeight"])
            .and_then(|v| v.as_i64())
            .unwrap_or(25),
        background_io_weight: doc
            .get_path(&["orchestration", "backgroundIoWeight"])
            .and_then(|v| v.as_i64())
            .unwrap_or(25),
        background_memory_high_pct: doc
            .get_path(&["orchestration", "backgroundMemoryHighPct"])
            .and_then(|v| v.as_i64())
            .unwrap_or(40),
        interactive_memory_low_pct: doc
            .get_path(&["orchestration", "interactiveMemoryLowPct"])
            .and_then(|v| v.as_i64())
            .unwrap_or(20),
        defer_maintenance_on_battery: doc
            .get_path(&["orchestration", "deferMaintenanceOnBattery"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        defer_maintenance_psi_limit: doc
            .get_path(&["orchestration", "deferMaintenancePsiLimit"])
            .and_then(|v| v.as_i64())
            .unwrap_or(15),
        runtime_process_audit: doc
            .get_path(&["security", "runtimeAudit"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
    }
}

pub fn update_orchestration_policy(
    cfg: &AppConfig,
    pol: &crate::autonomy::OrchestrationPolicy,
) -> Result<SaveOutcome, StateError> {
    if !(10..=100).contains(&pol.background_cpu_weight)
        || !(10..=100).contains(&pol.background_io_weight)
    {
        return Err(StateError::InvalidInput(
            "orchestration background CPU/IO weights must be between 10 and 100".into(),
        ));
    }
    if !(15..=80).contains(&pol.background_memory_high_pct) {
        return Err(StateError::InvalidInput(
            "orchestration.backgroundMemoryHighPct must be between 15 and 80".into(),
        ));
    }
    if !(5..=50).contains(&pol.interactive_memory_low_pct) {
        return Err(StateError::InvalidInput(
            "orchestration.interactiveMemoryLowPct must be between 5 and 50".into(),
        ));
    }
    if !(5..=60).contains(&pol.defer_maintenance_psi_limit) {
        return Err(StateError::InvalidInput(
            "orchestration.deferMaintenancePsiLimit must be between 5 and 60".into(),
        ));
    }
    mutate_manifest(
        cfg,
        &format!(
            "Updated cgroup v2 orchestration & runtime audit policy (enable={}, bgCpu={}, bgMemHigh={}%, psiGate={}%, runtimeAudit={})",
            pol.enable,
            pol.background_cpu_weight,
            pol.background_memory_high_pct,
            pol.defer_maintenance_psi_limit,
            pol.runtime_process_audit
        ),
        |doc| {
            doc.set_path(&["orchestration", "enable"], JsonValue::Bool(pol.enable));
            doc.set_path(
                &["orchestration", "backgroundCpuWeight"],
                JsonValue::Number(pol.background_cpu_weight as f64),
            );
            doc.set_path(
                &["orchestration", "backgroundIoWeight"],
                JsonValue::Number(pol.background_io_weight as f64),
            );
            doc.set_path(
                &["orchestration", "backgroundMemoryHighPct"],
                JsonValue::Number(pol.background_memory_high_pct as f64),
            );
            doc.set_path(
                &["orchestration", "interactiveMemoryLowPct"],
                JsonValue::Number(pol.interactive_memory_low_pct as f64),
            );
            doc.set_path(
                &["orchestration", "deferMaintenanceOnBattery"],
                JsonValue::Bool(pol.defer_maintenance_on_battery),
            );
            doc.set_path(
                &["orchestration", "deferMaintenancePsiLimit"],
                JsonValue::Number(pol.defer_maintenance_psi_limit as f64),
            );
            doc.set_path(
                &["security", "runtimeAudit"],
                JsonValue::Bool(pol.runtime_process_audit),
            );
            Ok(())
        },
    )
}

pub fn get_resilience_policy(doc: &JsonValue) -> crate::resilience::ResiliencePolicy {
    crate::resilience::ResiliencePolicy {
        enable: doc
            .get_path(&["resilience", "enable"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        config_drift_check: doc
            .get_path(&["resilience", "configDriftCheck"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        incident_correlation: doc
            .get_path(&["resilience", "incidentCorrelation"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        hardware_trends: doc
            .get_path(&["resilience", "hardwareTrends"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        post_activation_verify: doc
            .get_path(&["resilience", "postActivationVerify"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        max_rpo_hours: doc
            .get_path(&["resilience", "maxRpoHours"])
            .and_then(|v| v.as_i64())
            .unwrap_or(36),
        min_verified_snapshots: doc
            .get_path(&["resilience", "minVerifiedSnapshots"])
            .and_then(|v| v.as_i64())
            .unwrap_or(1),
        network_flap_threshold: doc
            .get_path(&["resilience", "networkFlapThreshold"])
            .and_then(|v| v.as_i64())
            .unwrap_or(3),
        off_host_target: doc
            .get_path(&["resilience", "offHostTarget"])
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string),
    }
}

pub fn update_resilience_policy(
    cfg: &AppConfig,
    pol: &crate::resilience::ResiliencePolicy,
) -> Result<SaveOutcome, StateError> {
    if !(1..=720).contains(&pol.max_rpo_hours) {
        return Err(StateError::InvalidInput(
            "resilience.maxRpoHours must be between 1 and 720".into(),
        ));
    }
    if !(1..=30).contains(&pol.min_verified_snapshots) {
        return Err(StateError::InvalidInput(
            "resilience.minVerifiedSnapshots must be between 1 and 30".into(),
        ));
    }
    if !(2..=20).contains(&pol.network_flap_threshold) {
        return Err(StateError::InvalidInput(
            "resilience.networkFlapThreshold must be between 2 and 20".into(),
        ));
    }
    if let Some(ref target) = pol.off_host_target {
        if !target.trim().is_empty() && !crate::resilience::is_valid_off_host_target(target) {
            return Err(StateError::InvalidInput(
                "resilience.offHostTarget must be a valid ssh://, btrfs://, s3://, or /mnt/ target without unsafe characters"
                    .into(),
            ));
        }
    }
    mutate_manifest(
        cfg,
        &format!(
            "Updated predictive resilience policy (enable={}, drift={}, incidents={}, rpo={}h, postVerify={})",
            pol.enable,
            pol.config_drift_check,
            pol.incident_correlation,
            pol.max_rpo_hours,
            pol.post_activation_verify
        ),
        |doc| {
            doc.set_path(&["resilience", "enable"], JsonValue::Bool(pol.enable));
            doc.set_path(
                &["resilience", "configDriftCheck"],
                JsonValue::Bool(pol.config_drift_check),
            );
            doc.set_path(
                &["resilience", "incidentCorrelation"],
                JsonValue::Bool(pol.incident_correlation),
            );
            doc.set_path(
                &["resilience", "hardwareTrends"],
                JsonValue::Bool(pol.hardware_trends),
            );
            doc.set_path(
                &["resilience", "postActivationVerify"],
                JsonValue::Bool(pol.post_activation_verify),
            );
            doc.set_path(
                &["resilience", "maxRpoHours"],
                JsonValue::Number(pol.max_rpo_hours as f64),
            );
            doc.set_path(
                &["resilience", "minVerifiedSnapshots"],
                JsonValue::Number(pol.min_verified_snapshots as f64),
            );
            doc.set_path(
                &["resilience", "networkFlapThreshold"],
                JsonValue::Number(pol.network_flap_threshold as f64),
            );
            doc.set_path(
                &["resilience", "offHostTarget"],
                match &pol.off_host_target {
                    Some(t) if !t.trim().is_empty() => JsonValue::String(t.trim().to_string()),
                    _ => JsonValue::Null,
                },
            );
            Ok(())
        },
    )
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
    pub smartd: bool,
    pub tpm2_unlock: bool,
    pub tmpfs_root_size: String,
    pub tmpfs_tmp_size: String,
    pub zram_percent: i64,
    pub zram_max_gib: i64,
    pub btrfs_auto_balance: bool,
    pub kernel: String,
    pub virtualization: String,
    pub fwupd: bool,
    pub thunderbolt: bool,
    pub sensors: bool,
    pub battery_charge_limit: Option<i64>,
    pub nvidia_open: bool,
    pub gpus: Vec<String>,
    pub prime_intel: Option<String>,
    pub prime_amd: Option<String>,
    pub prime_nvidia: Option<String>,
    pub dns: String,
    pub dns_over_tls: String,
    pub dnssec: String,
    pub mdns: bool,
    pub mac_randomization: bool,
    pub tailscale: bool,
    pub nts: bool,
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
    pub nix_daemon_isolation: bool,
    pub gamemode: bool,
    pub thermald: bool,
    pub irqbalance: bool,
    pub oomd_memory_pressure_limit: i64,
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
    let gaming_feat = doc
        .get_path(&["features", "gaming"])
        .and_then(|v| v.as_bool())
        .unwrap_or(profile == "gaming");
    let printing_feat = doc
        .get_path(&["features", "printing"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let scanning_feat = doc
        .get_path(&["features", "scanning"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let hardening = doc
        .get_path(&["security", "hardening"])
        .and_then(|v| v.as_str())
        .unwrap_or("standard");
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
        smartd: doc
            .get_path(&["storage", "smartd"])
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        tpm2_unlock: doc
            .get_path(&["storage", "tpm2Unlock"])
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
        btrfs_auto_balance: doc
            .get_path(&["storage", "btrfsAutoBalance"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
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
        thunderbolt: doc
            .get_path(&["hardware", "thunderbolt"])
            .and_then(|v| v.as_bool())
            .unwrap_or(profile == "laptop" || profile == "workstation"),
        sensors: doc
            .get_path(&["hardware", "sensors"])
            .and_then(|v| v.as_bool())
            .unwrap_or(profile == "laptop"),
        battery_charge_limit: doc
            .get_path(&["hardware", "batteryChargeLimit"])
            .and_then(|v| v.as_i64()),
        nvidia_open: doc
            .get_path(&["hardware", "nvidiaOpen"])
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        gpus: doc.get_string_list(&["hardware", "gpu"]),
        prime_intel: opt_str(&["hardware", "prime", "intelBusId"]),
        prime_amd: opt_str(&["hardware", "prime", "amdgpuBusId"]),
        prime_nvidia: opt_str(&["hardware", "prime", "nvidiaBusId"]),
        dns: doc
            .get_path(&["network", "dns"])
            .and_then(|v| v.as_str())
            .unwrap_or("system")
            .to_string(),
        dns_over_tls: doc
            .get_path(&["network", "dnsOverTls"])
            .and_then(|v| v.as_str())
            .unwrap_or("opportunistic")
            .to_string(),
        dnssec: doc
            .get_path(&["network", "dnssec"])
            .and_then(|v| v.as_str())
            .unwrap_or("allow-downgrade")
            .to_string(),
        mdns: doc
            .get_path(&["network", "mdns"])
            .and_then(|v| v.as_bool())
            .unwrap_or(printing_feat || scanning_feat),
        mac_randomization: doc
            .get_path(&["network", "macRandomization"])
            .and_then(|v| v.as_bool())
            .unwrap_or(profile == "laptop" || profile == "powersave"),
        tailscale: doc
            .get_path(&["network", "tailscale"])
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        nts: doc
            .get_path(&["network", "nts"])
            .and_then(|v| v.as_bool())
            .unwrap_or(hardening == "strict"),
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
                doc.get_string_list(&["network", "qos", "udpPorts"])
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
        nix_daemon_isolation: doc
            .get_path(&["performance", "nixDaemonIsolation"])
            .and_then(|v| v.as_bool())
            .unwrap_or(profile != "server"),
        gamemode: doc
            .get_path(&["performance", "gamemode"])
            .and_then(|v| v.as_bool())
            .unwrap_or(gaming_feat || profile == "gaming"),
        thermald: doc
            .get_path(&["performance", "thermald"])
            .and_then(|v| v.as_bool())
            .unwrap_or(profile == "laptop" || profile == "powersave"),
        irqbalance: doc
            .get_path(&["performance", "irqbalance"])
            .and_then(|v| v.as_bool())
            .unwrap_or(profile == "workstation" || profile == "server"),
        oomd_memory_pressure_limit: doc
            .get_path(&["performance", "oomdMemoryPressureLimit"])
            .and_then(|v| v.as_i64())
            .unwrap_or(80),
    }
}

pub fn apply_setup_spec(
    cfg: &AppConfig,
    spec: &SystemSetupSpec,
) -> Result<SaveOutcome, StateError> {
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
    if !dns_over_tls_modes().contains(&spec.dns_over_tls.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid DNS-over-TLS mode '{}'",
            spec.dns_over_tls
        )));
    }
    if spec.dns_over_tls == "strict" && spec.dns == "system" {
        return Err(StateError::InvalidInput(
            "DNS-over-TLS 'strict' requires a DoT-capable DNS provider (cloudflare, quad9, or mullvad), not 'system'"
                .into(),
        ));
    }
    if !dnssec_modes().contains(&spec.dnssec.as_str()) {
        return Err(StateError::InvalidInput(format!(
            "invalid DNSSEC mode '{}'",
            spec.dnssec
        )));
    }
    if spec.tpm2_unlock && !spec.encryption {
        return Err(StateError::InvalidInput(
            "storage.tpm2Unlock requires storage.encryption = true".into(),
        ));
    }
    if let Some(lim) = spec.battery_charge_limit {
        if !(40..=100).contains(&lim) {
            return Err(StateError::InvalidInput(
                "hardware.batteryChargeLimit must be between 40 and 100 (or null)".into(),
            ));
        }
    }
    if !(50..=95).contains(&spec.oomd_memory_pressure_limit) {
        return Err(StateError::InvalidInput(
            "performance.oomdMemoryPressureLimit must be between 50 and 95".into(),
        ));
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

            doc.set_path(
                &["theme", "palette"],
                JsonValue::String(spec.palette.clone()),
            );

            doc.set_path(
                &["storage", "disk"],
                JsonValue::String(spec.disk.trim().into()),
            );
            doc.set_path(&["storage", "encryption"], JsonValue::Bool(spec.encryption));
            doc.set_path(&["storage", "smartd"], JsonValue::Bool(spec.smartd));
            doc.set_path(
                &["storage", "tpm2Unlock"],
                JsonValue::Bool(spec.tpm2_unlock),
            );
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
                &["storage", "btrfsAutoBalance"],
                JsonValue::Bool(spec.btrfs_auto_balance),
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
            doc.set_path(
                &["hardware", "kernel"],
                JsonValue::String(spec.kernel.clone()),
            );
            doc.set_path(&["hardware", "fwupd"], JsonValue::Bool(spec.fwupd));
            doc.set_path(
                &["hardware", "thunderbolt"],
                JsonValue::Bool(spec.thunderbolt),
            );
            doc.set_path(&["hardware", "sensors"], JsonValue::Bool(spec.sensors));
            doc.set_path(
                &["hardware", "batteryChargeLimit"],
                match spec.battery_charge_limit {
                    Some(v) => JsonValue::Number(v as f64),
                    None => JsonValue::Null,
                },
            );

            doc.set_path(&["network", "dns"], JsonValue::String(spec.dns.clone()));
            doc.set_path(
                &["network", "dnsOverTls"],
                JsonValue::String(spec.dns_over_tls.clone()),
            );
            doc.set_path(
                &["network", "dnssec"],
                JsonValue::String(spec.dnssec.clone()),
            );
            doc.set_path(&["network", "mdns"], JsonValue::Bool(spec.mdns));
            doc.set_path(
                &["network", "macRandomization"],
                JsonValue::Bool(spec.mac_randomization),
            );
            doc.set_path(&["network", "tailscale"], JsonValue::Bool(spec.tailscale));
            doc.set_path(&["network", "nts"], JsonValue::Bool(spec.nts));
            doc.set_path(&["network", "tcpBbr"], JsonValue::Bool(spec.tcp_bbr));
            doc.set_path(
                &["network", "tcpMtuProbing"],
                JsonValue::Bool(spec.tcp_mtu_probing),
            );
            doc.set_path(
                &["network", "sqm", "enable"],
                JsonValue::Bool(spec.sqm_enable),
            );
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
            doc.set_path(
                &["network", "qos", "enable"],
                JsonValue::Bool(spec.qos_enable),
            );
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

            doc.set_path(
                &["performance", "tuning"],
                JsonValue::Bool(spec.perf_tuning),
            );
            doc.set_path(
                &["performance", "scheduler"],
                JsonValue::String(spec.perf_scheduler.clone()),
            );
            doc.set_path(
                &["performance", "shaderCacheMaxGiB"],
                JsonValue::Number(spec.shader_cache_max_gib as f64),
            );
            doc.set_path(
                &["performance", "nixDaemonIsolation"],
                JsonValue::Bool(spec.nix_daemon_isolation),
            );
            doc.set_path(&["performance", "gamemode"], JsonValue::Bool(spec.gamemode));
            doc.set_path(&["performance", "thermald"], JsonValue::Bool(spec.thermald));
            doc.set_path(
                &["performance", "irqbalance"],
                JsonValue::Bool(spec.irqbalance),
            );
            doc.set_path(
                &["performance", "oomdMemoryPressureLimit"],
                JsonValue::Number(spec.oomd_memory_pressure_limit as f64),
            );
            Ok(())
        },
    )
}

// ── Declarative Additional Local Users (`extraUsers`) ───────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtraUserEntry {
    pub username: String,
    pub wheel: bool,
    pub authorized_keys: Vec<String>,
}

pub fn list_extra_users(doc: &JsonValue) -> Vec<ExtraUserEntry> {
    doc.get("extraUsers")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|u| {
                    let username = u.get("username").and_then(|v| v.as_str())?.to_string();
                    let wheel = u.get("wheel").and_then(|v| v.as_bool()).unwrap_or(false);
                    let authorized_keys = u.get_string_list(&["authorizedKeys"]);
                    Some(ExtraUserEntry {
                        username,
                        wheel,
                        authorized_keys,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn upsert_extra_user(
    cfg: &AppConfig,
    raw_username: &str,
    wheel: bool,
) -> Result<SaveOutcome, StateError> {
    let user = raw_username.trim();
    if !is_valid_username(user) {
        return Err(StateError::InvalidInput(format!(
            "invalid or reserved username '{}' (must match ^[a-z_][a-z0-9_-]{{0,30}}$ and not be reserved)",
            user
        )));
    }
    mutate_manifest(
        cfg,
        &format!("Configured extra user '{}' (wheel={})", user, wheel),
        |doc| {
            let primary = doc
                .get("username")
                .and_then(|v| v.as_str())
                .unwrap_or("user");
            if primary == user {
                return Err(StateError::InvalidInput(format!(
                    "'{}' is already the primary user account",
                    user
                )));
            }
            let mut users: Vec<JsonValue> = doc
                .get("extraUsers")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let mut updated = false;
            for entry in &mut users {
                if entry.get("username").and_then(|v| v.as_str()) == Some(user) {
                    entry.set("wheel", JsonValue::Bool(wheel));
                    updated = true;
                }
            }
            if !updated {
                users.push(JsonValue::Object(vec![
                    ("username".into(), JsonValue::String(user.to_string())),
                    ("wheel".into(), JsonValue::Bool(wheel)),
                    ("authorizedKeys".into(), JsonValue::Array(Vec::new())),
                ]));
            }
            doc.set("extraUsers", JsonValue::Array(users));
            Ok(())
        },
    )
}

pub fn remove_extra_user(cfg: &AppConfig, raw_username: &str) -> Result<SaveOutcome, StateError> {
    let user = raw_username.trim();
    if user.is_empty() {
        return Err(StateError::InvalidInput(
            "Specify a username to remove.".into(),
        ));
    }
    mutate_manifest(cfg, &format!("Removed extra user '{}'", user), |doc| {
        let mut users: Vec<JsonValue> = doc
            .get("extraUsers")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let before = users.len();
        users.retain(|u| u.get("username").and_then(|v| v.as_str()) != Some(user));
        if users.len() == before {
            return Err(StateError::InvalidInput(format!(
                "Extra user '{}' was not found in manifest.json",
                user
            )));
        }
        doc.set("extraUsers", JsonValue::Array(users));
        Ok(())
    })
}

pub fn export_manifest_to_file(cfg: &AppConfig, dest: &Path) -> Result<String, String> {
    let doc = load_or_default_manifest(cfg);
    let content = format!("{}\n", doc.to_string_pretty());
    if cfg.dry_run.value {
        return Ok(format!(
            "[Simulation Mode] Would export manifest.json to {}",
            dest.display()
        ));
    }
    fs::write(dest, content.as_bytes())
        .map_err(|e| format!("failed to write {}: {}", dest.display(), e))?;
    Ok(format!("Exported Schema v2 manifest to {}", dest.display()))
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
        let dir =
            env::temp_dir().join(format!("strata-state-test-{}-{}", name, std::process::id()));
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
            updated
                .get_path(&["performance", "tuning"])
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(
            updated
                .get_path(&["performance", "scheduler"])
                .and_then(|v| v.as_str()),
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
        fs::write(
            user_persist.join(".test-gtkrc"),
            b"gtk-theme-name=\"Breeze-Dark\"\n",
        )
        .unwrap();
        let sys_persist = cfg.persist_root.value.join("etc");
        fs::create_dir_all(&sys_persist).unwrap();
        fs::write(sys_persist.join("test-token"), b"abc\n").unwrap();

        // 1. Reject adding an existing regular file as a Directory
        assert!(matches!(
            add_persist_path(
                &cfg,
                PersistScope::User,
                PersistKind::Directory,
                ".test-gtkrc"
            ),
            Err(StateError::InvalidInput(_))
        ));
        assert!(matches!(
            add_persist_path(
                &cfg,
                PersistScope::System,
                PersistKind::Directory,
                "/etc/test-token"
            ),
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
            add_persist_path(
                &cfg,
                PersistScope::User,
                PersistKind::Directory,
                ".test-gtkrc"
            ),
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
            add_persist_path(
                &cfg,
                PersistScope::System,
                PersistKind::Directory,
                "/etc/machine-id"
            ),
            Err(StateError::InvalidInput(_))
        ));
        std::env::remove_var("STRATA_PERSISTENCE_JSON");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_expanded_subsystem_state_roundtrip_and_guards() {
        let (dir, cfg) = test_cfg("expanded");

        // All 9 contract features toggleable
        for feat in ["virtualization", "scanning", "nixLd"] {
            set_feature(&cfg, feat, true).unwrap();
        }
        let doc = load_manifest(&cfg.manifest_path.value).unwrap();
        let fl = list_features(&doc);
        assert_eq!(fl.len(), 9);
        assert!(
            fl.iter()
                .find(|f| f.name == "virtualization")
                .unwrap()
                .enabled
        );
        assert!(fl.iter().find(|f| f.name == "scanning").unwrap().enabled);
        assert!(fl.iter().find(|f| f.name == "nixLd").unwrap().enabled);

        // Recovery policy round-trip + invalid bounds
        let rec = RecoveryPolicy {
            enable: true,
            schedule: "hourly".into(),
            retention: 24,
            min_free_percent: 15,
            pre_rebuild_snapshot: false,
            boot_health_check: true,
        };
        update_recovery_policy(&cfg, &rec).unwrap();
        assert_eq!(
            get_recovery_policy(&load_manifest(&cfg.manifest_path.value).unwrap()),
            rec
        );

        // Intelligence & self-heal policy round-trip + invalid bounds
        let intel = IntelligencePolicy {
            self_heal_enable: true,
            self_heal_mode: "aggressive".into(),
            interval_secs: 45,
            cooldown_secs: 180,
            max_retries_per_hour: 4,
            storage_intelligence: true,
            security_integrity_monitor: true,
            performance_adaptive: true,
            thermal_guard_c: 82,
            network_watchdog: true,
        };
        update_intelligence_policy(&cfg, &intel).unwrap();
        assert_eq!(
            get_intelligence_policy(&load_manifest(&cfg.manifest_path.value).unwrap()),
            intel
        );
        assert!(matches!(
            update_intelligence_policy(
                &cfg,
                &IntelligencePolicy {
                    self_heal_mode: "invalid".into(),
                    ..intel
                }
            ),
            Err(StateError::InvalidInput(_))
        ));
        assert!(matches!(
            update_recovery_policy(
                &cfg,
                &RecoveryPolicy {
                    enable: true,
                    schedule: "monthly".into(),
                    retention: 10,
                    min_free_percent: 10,
                    pre_rebuild_snapshot: true,
                    boot_health_check: true,
                }
            ),
            Err(StateError::InvalidInput(_))
        ));

        // Desktop prefs round-trip + invalid temperature
        let dp = DesktopDisplayPrefs {
            motion_profile: "reduced-motion".into(),
            audio_profile: "low-latency".into(),
            kde_connect: true,
            night_light_enable: true,
            night_light_temperature: 3900,
        };
        update_desktop_prefs(&cfg, &dp).unwrap();
        assert_eq!(
            get_desktop_prefs(&load_manifest(&cfg.manifest_path.value).unwrap()),
            dp
        );
        assert!(matches!(
            update_desktop_prefs(
                &cfg,
                &DesktopDisplayPrefs {
                    night_light_temperature: 9000,
                    ..dp
                }
            ),
            Err(StateError::InvalidInput(_))
        ));

        // Security spec round-trip + invalid ports
        let sec = SecurityPolicySpec {
            hardening: "strict".into(),
            firewall: true,
            allowed_tcp_ports: vec!["8080".into(), "8000-8010".into()],
            allowed_udp_ports: vec!["51820".into()],
            apparmor: true,
            usb_guard: true,
            fido2: true,
            auditd: true,
            ssh_enable: true,
            ssh_port: 2222,
            password_authentication: true,
        };
        update_security_spec(&cfg, &sec).unwrap();
        let ss = get_security_status(&load_manifest(&cfg.manifest_path.value).unwrap());
        assert_eq!(ss.allowed_tcp_ports, vec!["8080", "8000-8010"]);
        assert_eq!(ss.allowed_udp_ports, vec!["51820"]);
        assert_eq!(ss.ssh_port, 2222);
        assert!(ss.apparmor && ss.usb_guard && ss.fido2 && ss.auditd);
        assert!(matches!(
            update_security_spec(
                &cfg,
                &SecurityPolicySpec {
                    allowed_tcp_ports: vec!["080".into()],
                    ..sec.clone()
                }
            ),
            Err(StateError::InvalidInput(_))
        ));
        assert!(matches!(
            update_security_spec(&cfg, &SecurityPolicySpec { ssh_port: 0, ..sec }),
            Err(StateError::InvalidInput(_))
        ));

        // Performance policy + SystemSetupSpec cross-checks
        let perf = PerformanceTuningSpec {
            tuning: true,
            scheduler: "scx_bpfland".into(),
            shader_cache_max_gib: 8,
            nix_daemon_isolation: true,
            gamemode: true,
            thermald: true,
            irqbalance: true,
            oomd_memory_pressure_limit: 75,
        };
        update_performance_policy(&cfg, &perf).unwrap();
        let mut setup = extract_setup_spec(&load_manifest(&cfg.manifest_path.value).unwrap());
        assert!(setup.gamemode && setup.thermald && setup.irqbalance);
        assert_eq!(setup.oomd_memory_pressure_limit, 75);

        setup.tpm2_unlock = true;
        setup.encryption = false;
        assert!(matches!(
            apply_setup_spec(&cfg, &setup),
            Err(StateError::InvalidInput(_))
        ));
        setup.encryption = true;
        setup.dns = "system".into();
        setup.dns_over_tls = "strict".into();
        assert!(matches!(
            apply_setup_spec(&cfg, &setup),
            Err(StateError::InvalidInput(_))
        ));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_package_list_parsing_sorting_clearing_and_import_export() {
        assert_eq!(
            parse_package_input(
                "tmux, jq; htop\n# full comment line\nbat # inline comment\ntmux\n"
            ),
            vec!["tmux", "jq", "htop", "bat"]
        );

        let txt_pkgs =
            parse_package_list_file("# header\ntmux\nkdePackages.okular, bat; jq\n").unwrap();
        assert_eq!(txt_pkgs, vec!["tmux", "kdePackages.okular", "bat", "jq"]);

        let arr_pkgs = parse_package_list_file(r#"["zoxide", "tmux", "zoxide"]"#).unwrap();
        assert_eq!(arr_pkgs, vec!["zoxide", "tmux"]);

        let manifest_pkgs =
            parse_package_list_file(r#"{"schemaVersion":2,"extraPackages":["eza","starship"]}"#)
                .unwrap();
        assert_eq!(manifest_pkgs, vec!["eza", "starship"]);

        assert!(matches!(
            parse_package_list_file("tmux ../bad-attr"),
            Err(StateError::InvalidInput(_))
        ));
        assert!(matches!(
            parse_package_list_file("[123]"),
            Err(StateError::InvalidInput(_))
        ));
        assert!(matches!(
            parse_package_list_file("   \n# only comments\n"),
            Err(StateError::InvalidInput(_))
        ));

        let exported_txt =
            format_package_list_export(&["tmux".into(), "bat".into(), "tmux".into()], false);
        assert!(exported_txt.starts_with("# StrataOS"));
        assert_eq!(
            parse_package_list_file(&exported_txt).unwrap(),
            vec!["bat", "tmux"]
        );

        let exported_json = format_package_list_export(&["tmux".into(), "bat".into()], true);
        assert_eq!(
            parse_package_list_file(&exported_json).unwrap(),
            vec!["bat", "tmux"]
        );

        let (dir, mut cfg) = test_cfg("pkg-workbench");
        add_packages(&cfg, &["zoxide".into(), "bat".into(), "htop".into()]).unwrap();
        let dup_res = add_packages(&cfg, &["bat".into()]).unwrap();
        assert!(dup_res.message.contains("already declared"));

        sort_packages(&cfg).unwrap();
        let doc = load_manifest(&cfg.manifest_path.value).unwrap();
        assert_eq!(list_packages(&doc), vec!["bat", "htop", "zoxide"]);

        let export_txt_path = dir.join("pkgs.txt");
        let exp_msg = export_packages_to_file(&cfg, &export_txt_path).unwrap();
        assert!(exp_msg.contains("3 declared package(s)"));
        let export_json_path = dir.join("pkgs.json");
        export_packages_to_file(&cfg, &export_json_path).unwrap();

        clear_packages(&cfg).unwrap();
        assert!(list_packages(&load_manifest(&cfg.manifest_path.value).unwrap()).is_empty());

        import_packages_from_file(&cfg, &export_txt_path).unwrap();
        assert_eq!(
            list_packages(&load_manifest(&cfg.manifest_path.value).unwrap()),
            vec!["bat", "htop", "zoxide"]
        );

        clear_packages(&cfg).unwrap();
        import_packages_from_file(&cfg, &export_json_path).unwrap();
        assert_eq!(
            list_packages(&load_manifest(&cfg.manifest_path.value).unwrap()),
            vec!["bat", "htop", "zoxide"]
        );

        // Dry-run export must not write file
        cfg.dry_run.set(true, crate::config::Origin::Override);
        let sim_path = dir.join("sim-export.txt");
        let sim_msg = export_packages_to_file(&cfg, &sim_path).unwrap();
        assert!(sim_msg.contains("[Simulation Mode]"));
        assert!(!sim_path.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_profile_comparison_bundles_extra_users_and_manifest_export() {
        let (dir, mut cfg) = test_cfg("profiles-users");
        let doc = load_manifest(&cfg.manifest_path.value).unwrap();

        // Profile comparison & feature overrides
        let cmp = compare_profiles(&doc, "server");
        assert!(cmp
            .iter()
            .any(|c| c.setting == "Desktop Environment" && c.changed));
        assert!(cmp
            .iter()
            .any(|c| c.setting == "sched_ext Scheduler" && c.changed));

        set_feature(&cfg, "containers", true).unwrap();
        let fl = list_features(&load_manifest(&cfg.manifest_path.value).unwrap());
        let cont = fl.iter().find(|f| f.name == "containers").unwrap();
        assert!(cont.enabled && cont.is_override && !cont.default_enabled);

        reset_feature_overrides(&cfg).unwrap();
        let fl2 = list_features(&load_manifest(&cfg.manifest_path.value).unwrap());
        let cont2 = fl2.iter().find(|f| f.name == "containers").unwrap();
        assert!(!cont2.enabled && !cont2.is_override);

        // Bundle export & import
        set_profile(&cfg, "workstation").unwrap();
        set_feature(&cfg, "nixLd", true).unwrap();
        let bundle_path = dir.join("preset.json");
        export_profile_bundle_to_file(&cfg, &bundle_path).unwrap();
        set_profile(&cfg, "desktop").unwrap();
        set_feature(&cfg, "nixLd", false).unwrap();
        import_profile_bundle_from_file(&cfg, &bundle_path).unwrap();
        let restored = load_manifest(&cfg.manifest_path.value).unwrap();
        assert_eq!(
            restored.get("profile").and_then(|v| v.as_str()),
            Some("workstation")
        );
        assert_eq!(
            restored
                .get_path(&["features", "nixLd"])
                .and_then(|v| v.as_bool()),
            Some(true)
        );

        // extraUsers CRUD + primary collision guard
        upsert_extra_user(&cfg, "bob", true).unwrap();
        let users = list_extra_users(&load_manifest(&cfg.manifest_path.value).unwrap());
        assert_eq!(users.len(), 1);
        assert_eq!(users[0].username, "bob");
        assert!(users[0].wheel);
        assert!(upsert_extra_user(&cfg, "user", false).is_err());
        assert!(upsert_extra_user(&cfg, "root", false).is_err());
        upsert_extra_user(&cfg, "bob", false).unwrap();
        assert!(!list_extra_users(&load_manifest(&cfg.manifest_path.value).unwrap())[0].wheel);
        remove_extra_user(&cfg, "bob").unwrap();
        assert!(list_extra_users(&load_manifest(&cfg.manifest_path.value).unwrap()).is_empty());

        // Manifest export respects dry-run
        let exp_path = dir.join("manifest-export.json");
        export_manifest_to_file(&cfg, &exp_path).unwrap();
        assert!(exp_path.exists());
        cfg.dry_run.set(true, crate::config::Origin::Override);
        let sim_exp = dir.join("manifest-sim.json");
        export_manifest_to_file(&cfg, &sim_exp).unwrap();
        assert!(!sim_exp.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_origin_edition_posture_and_switch() {
        let (dir, cfg) = test_cfg("origin-state");

        initialize_origin_manifest(&cfg).unwrap();
        let origin_doc = load_manifest(&cfg.manifest_path.value).unwrap();
        assert_eq!(get_edition(&origin_doc), "origin");
        let posture = evaluate_origin_posture(&origin_doc);
        assert_eq!(posture.edition, "origin");
        assert_eq!(posture.active_count, posture.total_count);
        assert_eq!(posture.total_count, 6);

        // Switch to standard with recommended defaults
        set_edition(&cfg, "standard", true).unwrap();
        let std_doc = load_manifest(&cfg.manifest_path.value).unwrap();
        assert_eq!(get_edition(&std_doc), "standard");
        assert_eq!(
            std_doc
                .get_path(&["selfHeal", "enable"])
                .and_then(|v| v.as_bool()),
            Some(true)
        );

        // Switch back to origin and verify all 6 safeguards restore
        set_edition(&cfg, "origin", true).unwrap();
        let restored = load_manifest(&cfg.manifest_path.value).unwrap();
        assert_eq!(get_edition(&restored), "origin");
        let restored_posture = evaluate_origin_posture(&restored);
        assert_eq!(restored_posture.active_count, restored_posture.total_count);
        assert_eq!(
            restored
                .get_path(&["network", "dns"])
                .and_then(|v| v.as_str()),
            Some("quad9")
        );

        // Invalid edition rejected cleanly
        assert!(matches!(
            set_edition(&cfg, "invalid-edition", false),
            Err(StateError::InvalidInput(_))
        ));

        let _ = fs::remove_dir_all(&dir);
    }
}
