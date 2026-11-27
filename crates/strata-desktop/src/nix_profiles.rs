//! Official `nix profile` Management Engine.
//!
//! Built directly on the official Nix CLI commands and profile symlink semantics:
//!   - `nix profile list --json`       — Inspect installed packages & manifest metadata
//!   - `nix profile add`               — Add packages/installables to a profile (initializes if missing)
//!   - `nix profile remove`            — Remove packages by element name (or `--all`)
//!   - `nix profile upgrade`           — Upgrade unlocked flake packages (single or `--all`)
//!   - `nix profile history`           — Display real generation history & top-level package deltas
//!   - `nix profile diff-closures`     — Show store closure differences between profile generations
//!   - `nix profile rollback`          — Roll back to previous generation or `--to <version>`
//!   - `nix profile wipe-history`      — Prune old non-current profile generations (`--older-than Nd`)

use crate::config::AppConfig;
use crate::doctor::CheckItem;
use crate::json::JsonValue;
use crate::lifecycle::run_streaming_command;
use crate::lock::format_unix_timestamp_utc;
use crate::schema::is_valid_pkg_attr;
use crate::ProgressEvent;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::UNIX_EPOCH;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileFormat {
    NixProfileV3,
    NixProfileV2,
    LegacyNixEnv,
    Empty,
    Uninitialized,
    Broken,
}

impl ProfileFormat {
    pub fn label(self) -> &'static str {
        match self {
            ProfileFormat::NixProfileV3 => "nix profile (v3)",
            ProfileFormat::NixProfileV2 => "nix profile (v2)",
            ProfileFormat::LegacyNixEnv => "Legacy nix-env",
            ProfileFormat::Empty => "Empty",
            ProfileFormat::Uninitialized => "Not Initialized",
            ProfileFormat::Broken => "Broken Link",
        }
    }

    pub fn is_compatible_with_nix_profile(self) -> bool {
        matches!(
            self,
            ProfileFormat::NixProfileV3
                | ProfileFormat::NixProfileV2
                | ProfileFormat::Empty
                | ProfileFormat::Uninitialized
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NixProfileSummary {
    pub name: String,
    pub path: PathBuf,
    pub target_store_path: String,
    pub current_generation: Option<u64>,
    pub generation_count: usize,
    pub package_count: usize,
    pub is_active: bool,
    pub format: ProfileFormat,
    pub modified_utc: String,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NixProfilePackage {
    pub element_name: String,
    pub attr_path: String,
    pub original_url: String,
    pub url: String,
    pub store_paths: Vec<String>,
    pub version: String,
    pub priority: i64,
    pub active: bool,
    pub upgradable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryChangeKind {
    Added,
    Removed,
    Changed,
    Info,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryChangeLine {
    pub kind: HistoryChangeKind,
    pub target: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileHistoryEntry {
    pub version: u64,
    pub date: String,
    pub previous_version: Option<u64>,
    pub changes: Vec<HistoryChangeLine>,
    pub current: bool,
    pub store_path: String,
    pub link_path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosureDiffSection {
    pub from_version: u64,
    pub to_version: u64,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NixProfileGeneration {
    pub number: u64,
    pub link_path: PathBuf,
    pub store_path: String,
    pub created_utc: String,
    pub current: bool,
    pub package_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NixEnvironmentInfo {
    pub nix_version: String,
    pub nix_available: bool,
    pub profiles_dir: PathBuf,
    pub default_profile_path: PathBuf,
    pub active_link_path: Option<PathBuf>,
    pub active_link_target: Option<String>,
    pub daemon_socket_present: bool,
    pub flakes_enabled: bool,
}

#[derive(Clone, Debug)]
pub struct NixProfilesSnapshot {
    pub env_info: NixEnvironmentInfo,
    pub profiles: Vec<NixProfileSummary>,
    pub selected_path: PathBuf,
    pub selected_name: String,
    pub selected_format: ProfileFormat,
    pub selected_error: Option<String>,
    pub packages: Vec<NixProfilePackage>,
    pub generations: Vec<NixProfileGeneration>,
    pub history: Vec<ProfileHistoryEntry>,
    pub history_raw: String,
    pub closure_diffs: Vec<ClosureDiffSection>,
    pub closure_diff_raw: String,
    pub diagnostics: Vec<CheckItem>,
}

// ── ANSI Stripping & Path Helpers ───────────────────────────────────────────

pub fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for nc in chars.by_ref() {
                    if nc.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn resolve_profiles_dir() -> PathBuf {
    if let Ok(explicit) = env::var("STRATA_NIX_PROFILES_DIR") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(xdg) = env::var("XDG_STATE_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("nix/profiles");
        }
    }
    env::var("HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|home| PathBuf::from(home).join(".local/state/nix/profiles"))
        .unwrap_or_else(|| PathBuf::from("/nix/var/nix/profiles/per-user/default"))
}

pub fn resolve_active_profile_link() -> Option<PathBuf> {
    if let Ok(explicit) = env::var("STRATA_NIX_ACTIVE_LINK") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    if let Ok(xdg) = env::var("XDG_STATE_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            let xdg_link = PathBuf::from(trimmed).join("nix/profile");
            if fs::symlink_metadata(&xdg_link).is_ok() {
                return Some(xdg_link);
            }
        }
    }
    let home_link = env::var("HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|h| PathBuf::from(h).join(".nix-profile"));
    if let Some(ref p) = home_link {
        if fs::symlink_metadata(p).is_ok() {
            return Some(p.clone());
        }
    }
    home_link
}

/// Resolves the canonical default user profile path managed by `nix profile`
/// when no `--profile` argument is passed (typically `~/.local/state/nix/profiles/profile`).
pub fn resolve_default_profile_path() -> PathBuf {
    let profiles_dir = resolve_profiles_dir();
    if let Some(active_link) = resolve_active_profile_link() {
        if let Ok(target) = fs::read_link(&active_link) {
            let resolved = if target.is_absolute() {
                target
            } else {
                active_link
                    .parent()
                    .unwrap_or_else(|| Path::new("/"))
                    .join(target)
            };
            // If active link points to e.g. `/home/user/.local/state/nix/profiles/profile`, use that.
            if resolved
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| is_generation_link_name(n).is_none())
            {
                return resolved;
            }
        }
    }
    profiles_dir.join("profile")
}

pub fn validate_profile_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err("Profile name must be 1 to 64 characters.".into());
    }
    let first = trimmed.as_bytes()[0];
    if !first.is_ascii_alphanumeric() {
        return Err("Profile name must start with an ASCII letter or digit.".into());
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("Profile name may contain only ASCII letters, digits, '-', or '_'.".into());
    }
    if trimmed == "system" || trimmed == "per-user" || trimmed.ends_with("-link") {
        return Err(format!(
            "Profile name '{}' is reserved or conflicts with generation link naming.",
            trimmed
        ));
    }
    Ok(trimmed.to_string())
}

pub fn validate_custom_profile_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a profile path or name.".into());
    }
    if trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r') {
        return Err("Profile path contains invalid control characters.".into());
    }
    // Expand leading `~/` to `$HOME/`
    let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
        let home =
            env::var("HOME").map_err(|_| "HOME environment variable is not set.".to_string())?;
        PathBuf::from(home).join(rest)
    } else if !trimmed.contains('/') {
        let clean = validate_profile_name(trimmed)?;
        resolve_profiles_dir().join(clean)
    } else {
        PathBuf::from(trimmed)
    };
    if !expanded.is_absolute() {
        return Err(
            "Custom profile path must be an absolute path (or a simple profile name).".into(),
        );
    }
    if !expanded
        .components()
        .all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
    {
        return Err("Profile path cannot contain '.' or '..' segments.".into());
    }
    if expanded == Path::new("/nix/var/nix/profiles/system") {
        return Err(
            "The NixOS system profile is managed via System Lifecycle, not `nix profile`.".into(),
        );
    }
    if expanded
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| is_generation_link_name(n).is_some())
    {
        return Err(
            "Select the profile link itself rather than an individual '-N-link' generation.".into(),
        );
    }
    Ok(expanded)
}

pub fn validate_installable(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(
            "Specify a package attribute or flake installable (e.g. ripgrep, nixpkgs#jq, or github:owner/repo#pkg)."
                .into(),
        );
    }
    if trimmed.len() > 240 {
        return Err("Installable specification must be 240 characters or fewer.".into());
    }
    if trimmed.starts_with('-') {
        return Err("Installable specification cannot start with '-'.".into());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(
            "Installable specification cannot contain whitespace or control characters.".into(),
        );
    }
    if trimmed.bytes().any(|b| {
        matches!(
            b,
            b';' | b'|' | b'&' | b'`' | b'$' | b'(' | b')' | b'<' | b'>' | b'\\' | b'\'' | b'"'
        )
    }) {
        return Err("Installable specification contains disallowed shell characters.".into());
    }
    Ok(trimmed.to_string())
}

pub fn resolve_installable_spec(raw: &str) -> Result<String, String> {
    let clean = validate_installable(raw)?;
    if clean.contains('#') || clean.starts_with("/nix/store/") {
        Ok(clean)
    } else if is_valid_pkg_attr(&clean) {
        Ok(format!("nixpkgs#{}", clean))
    } else {
        Err(format!(
            "Invalid package '{}': use a nixpkgs name (e.g. 'ripgrep') or flake installable (e.g. 'nixpkgs#ripgrep' or 'github:owner/repo#pkg').",
            clean
        ))
    }
}

pub fn parse_installable_list(raw: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for tok in raw.split(|c: char| c == ',' || c.is_whitespace()) {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        let spec = resolve_installable_spec(t)?;
        if !out.contains(&spec) {
            out.push(spec);
        }
    }
    if out.is_empty() {
        return Err(
            "Enter at least one package name or flake installable (e.g. ripgrep or nixpkgs#jq)."
                .into(),
        );
    }
    Ok(out)
}

pub fn validate_element_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 160 {
        return Err("Profile package element name must be 1..160 characters.".into());
    }
    if trimmed.starts_with('-') || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Invalid profile package element name.".into());
    }
    Ok(trimmed.to_string())
}

/// Extracts the version suffix from `/nix/store/<32-char-hash>-<pname>-<version>`.
pub fn extract_version_from_store_path(store_path: &str) -> String {
    let base = Path::new(store_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let rest = if base.len() > 33 && base.as_bytes().get(32) == Some(&b'-') {
        &base[33..]
    } else {
        base
    };
    let bytes = rest.as_bytes();
    for i in 0..bytes.len().saturating_sub(1) {
        if bytes[i] == b'-' && bytes[i + 1].is_ascii_digit() {
            return rest[i + 1..].to_string();
        }
    }
    String::new()
}

/// Determines whether a profile element's `originalUrl` is an unlocked flake reference
/// that `nix profile upgrade` can actually advance to a newer revision.
pub fn is_unlocked_flake_url(original_url: &str, locked_url: &str) -> bool {
    let orig = original_url.trim();
    if orig.is_empty() {
        return false;
    }
    // Locked URLs pinned with narHash or a 40-char commit rev in originalUrl cannot upgrade
    if orig.contains("narHash=") {
        return false;
    }
    if let Some(last_seg) = orig.split('?').next().and_then(|s| s.rsplit('/').next()) {
        if last_seg.len() == 40 && last_seg.bytes().all(|b| b.is_ascii_hexdigit()) {
            return false;
        }
    }
    if !locked_url.is_empty() && orig == locked_url && locked_url.contains("narHash=") {
        return false;
    }
    true
}

// ── Manifest / `nix profile list --json` Parsing ────────────────────────────

fn parse_element_entry(default_name: String, obj: &JsonValue) -> Option<NixProfilePackage> {
    if !obj.is_object() {
        return None;
    }
    let attr_path = obj
        .get("attrPath")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let original_url = obj
        .get("originalUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let url = obj
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let store_paths = obj.get_string_list(&["storePaths"]);
    let priority = obj.get("priority").and_then(|v| v.as_i64()).unwrap_or(5);
    let active = obj.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let element_name = if !default_name.is_empty() {
        default_name
    } else {
        attr_path
            .rsplit('.')
            .next()
            .unwrap_or("package")
            .to_string()
    };
    let version = store_paths
        .first()
        .map(|sp| extract_version_from_store_path(sp))
        .unwrap_or_default();
    let upgradable = is_unlocked_flake_url(&original_url, &url);

    Some(NixProfilePackage {
        element_name,
        attr_path,
        original_url,
        url,
        store_paths,
        version,
        priority,
        active,
        upgradable,
    })
}

pub fn parse_profile_manifest_json(
    raw: &str,
) -> Result<(ProfileFormat, Vec<NixProfilePackage>), String> {
    let doc = JsonValue::parse(raw).map_err(|e| format!("invalid profile manifest JSON: {}", e))?;
    let version = doc.get("version").and_then(|v| v.as_i64()).unwrap_or(0);

    let mut packages = Vec::new();
    let format = match doc.get("elements") {
        Some(el) if el.is_object() => {
            if let Some(entries) = el.as_object() {
                for (name, val) in entries {
                    if let Some(pkg) = parse_element_entry(name.clone(), val) {
                        packages.push(pkg);
                    }
                }
            }
            if version == 3 {
                ProfileFormat::NixProfileV3
            } else {
                ProfileFormat::NixProfileV2
            }
        }
        Some(el) if el.as_array().is_some() => {
            if let Some(arr) = el.as_array() {
                for (idx, val) in arr.iter().enumerate() {
                    let fallback = val
                        .get("attrPath")
                        .and_then(|v| v.as_str())
                        .and_then(|ap| ap.rsplit('.').next())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("element-{}", idx));
                    if let Some(pkg) = parse_element_entry(fallback, val) {
                        packages.push(pkg);
                    }
                }
            }
            ProfileFormat::NixProfileV2
        }
        _ => {
            return Err("unrecognized Nix profile manifest.json format".into());
        }
    };

    packages.sort_by(|a, b| {
        a.element_name
            .to_ascii_lowercase()
            .cmp(&b.element_name.to_ascii_lowercase())
            .then_with(|| a.element_name.cmp(&b.element_name))
    });
    Ok((format, packages))
}

fn nix_profile_cmd(subcommand: &str, profile_path: &Path) -> Command {
    let mut cmd = Command::new("nix");
    cmd.stdin(Stdio::null())
        .args([
            "--extra-experimental-features",
            "nix-command flakes",
            "profile",
            subcommand,
            "--profile",
        ])
        .arg(profile_path);
    cmd
}

pub fn detect_profile_format(profile_path: &Path) -> (ProfileFormat, Vec<String>) {
    let mut issues = Vec::new();
    match fs::symlink_metadata(profile_path) {
        Err(_) => (ProfileFormat::Uninitialized, issues),
        Ok(_) => {
            if !profile_path.exists() {
                issues.push(format!(
                    "Profile symlink '{}' points to a missing store path.",
                    profile_path.display()
                ));
                return (ProfileFormat::Broken, issues);
            }
            let manifest_json = profile_path.join("manifest.json");
            let manifest_nix = profile_path.join("manifest.nix");
            if manifest_json.is_file() {
                match fs::read_to_string(&manifest_json)
                    .ok()
                    .and_then(|raw| parse_profile_manifest_json(&raw).ok())
                {
                    Some((fmt, pkgs)) => {
                        if pkgs.is_empty() {
                            (ProfileFormat::Empty, issues)
                        } else {
                            (fmt, issues)
                        }
                    }
                    None => {
                        issues.push("Profile manifest.json could not be parsed.".into());
                        (ProfileFormat::Broken, issues)
                    }
                }
            } else if manifest_nix.is_file() {
                issues.push(
                    "Legacy `nix-env` profile (manifest.nix) is incompatible with `nix profile` commands."
                        .into(),
                );
                (ProfileFormat::LegacyNixEnv, issues)
            } else {
                (ProfileFormat::Empty, issues)
            }
        }
    }
}

/// Runs the official `nix profile list --json --profile <path>` command, falling back
/// to direct `manifest.json` inspection only if the `nix` CLI is unavailable in a test sandbox.
pub fn list_profile_packages(profile_path: &Path) -> Result<Vec<NixProfilePackage>, String> {
    let (fmt, issues) = detect_profile_format(profile_path);
    match fmt {
        ProfileFormat::Uninitialized => return Ok(Vec::new()),
        ProfileFormat::LegacyNixEnv => {
            return Err(issues.join(" "));
        }
        ProfileFormat::Broken => {
            return Err(issues.join(" "));
        }
        _ => {}
    }

    match nix_profile_cmd("list", profile_path).arg("--json").output() {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let (_, pkgs) = parse_profile_manifest_json(&stdout)?;
            Ok(pkgs)
        }
        Ok(out) => {
            let stderr = strip_ansi_codes(&String::from_utf8_lossy(&out.stderr))
                .trim()
                .to_string();
            // If profile is a valid local manifest (e.g. unit test mock dir outside /nix/store),
            // read manifest.json as fallback; otherwise surface the real Nix error.
            let manifest_json = profile_path.join("manifest.json");
            if manifest_json.is_file() && stderr.contains("is not in the Nix store") {
                let raw = fs::read_to_string(&manifest_json)
                    .map_err(|e| format!("failed to read {}: {}", manifest_json.display(), e))?;
                let (_, pkgs) = parse_profile_manifest_json(&raw)?;
                return Ok(pkgs);
            }
            Err(if stderr.is_empty() {
                "nix profile list failed".into()
            } else {
                stderr
            })
        }
        Err(_) => {
            let manifest_json = profile_path.join("manifest.json");
            if manifest_json.is_file() {
                let raw = fs::read_to_string(&manifest_json)
                    .map_err(|e| format!("failed to read {}: {}", manifest_json.display(), e))?;
                let (_, pkgs) = parse_profile_manifest_json(&raw)?;
                return Ok(pkgs);
            }
            Ok(Vec::new())
        }
    }
}

// ── Official `nix profile history` & `nix profile diff-closures` Parsers ────

pub fn parse_profile_history_output(raw: &str) -> Vec<ProfileHistoryEntry> {
    let clean = strip_ansi_codes(raw);
    let mut entries: Vec<ProfileHistoryEntry> = Vec::new();

    for line in clean.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Version ") {
            // Format: `Version 2 (2026-11-27) <- 1:` or `Version 1 (2026-11-27):`
            let mut parts = rest.split_whitespace();
            let ver = parts
                .next()
                .and_then(|s| s.trim_end_matches(':').parse::<u64>().ok());
            if let Some(version) = ver {
                let date = rest
                    .find('(')
                    .and_then(|s| {
                        rest[s + 1..]
                            .find(')')
                            .map(|e| rest[s + 1..s + 1 + e].trim().to_string())
                    })
                    .unwrap_or_default();
                let previous_version = rest
                    .split_once("<-")
                    .and_then(|(_, after)| after.trim().trim_end_matches(':').parse::<u64>().ok());
                entries.push(ProfileHistoryEntry {
                    version,
                    date,
                    previous_version,
                    changes: Vec::new(),
                    current: false,
                    store_path: String::new(),
                    link_path: None,
                });
                continue;
            }
        }

        if let Some(cur) = entries.last_mut() {
            if let Some((target, detail_raw)) = trimmed.split_once(": ") {
                let detail = detail_raw.trim().to_string();
                let kind = if detail.starts_with("∅ ->") || detail.starts_with("∅ →") {
                    HistoryChangeKind::Added
                } else if detail.ends_with("-> ∅") || detail.ends_with("→ ∅") {
                    HistoryChangeKind::Removed
                } else if detail.contains("->") || detail.contains('→') {
                    HistoryChangeKind::Changed
                } else {
                    HistoryChangeKind::Info
                };
                cur.changes.push(HistoryChangeLine {
                    kind,
                    target: target.trim().to_string(),
                    detail,
                });
            } else {
                cur.changes.push(HistoryChangeLine {
                    kind: HistoryChangeKind::Info,
                    target: String::new(),
                    detail: trimmed.to_string(),
                });
            }
        }
    }

    entries
}

pub fn parse_diff_closures_output(raw: &str) -> Vec<ClosureDiffSection> {
    let clean = strip_ansi_codes(raw);
    let mut sections: Vec<ClosureDiffSection> = Vec::new();

    for line in clean.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Version ") {
            let header = rest.trim_end_matches(':');
            let arrow_split = header
                .split_once(" -> ")
                .or_else(|| header.split_once(" → "));
            if let Some((a, b)) = arrow_split {
                if let (Ok(from_v), Ok(to_v)) = (a.trim().parse::<u64>(), b.trim().parse::<u64>()) {
                    sections.push(ClosureDiffSection {
                        from_version: from_v,
                        to_version: to_v,
                        lines: Vec::new(),
                    });
                    continue;
                }
            }
        }
        if let Some(cur) = sections.last_mut() {
            cur.lines.push(trimmed.to_string());
        }
    }

    sections
}

pub fn profile_history(profile_path: &Path) -> Result<(Vec<ProfileHistoryEntry>, String), String> {
    let (fmt, issues) = detect_profile_format(profile_path);
    if fmt == ProfileFormat::Uninitialized {
        return Ok((Vec::new(), String::new()));
    }
    if fmt == ProfileFormat::LegacyNixEnv {
        return Err(issues.join(" "));
    }

    let out = nix_profile_cmd("history", profile_path)
        .output()
        .map_err(|e| format!("failed to run `nix profile history`: {}", e))?;
    if !out.status.success() {
        let stderr = strip_ansi_codes(&String::from_utf8_lossy(&out.stderr))
            .trim()
            .to_string();
        return Err(if stderr.is_empty() {
            "nix profile history failed".into()
        } else {
            stderr
        });
    }
    let raw = strip_ansi_codes(&String::from_utf8_lossy(&out.stdout))
        .trim()
        .to_string();
    let mut entries = parse_profile_history_output(&raw);

    // Enrich with generation symlink metadata (`current`, `store_path`, `link_path`)
    let gens = list_profile_generations(profile_path);
    let gen_map: BTreeMap<u64, &NixProfileGeneration> =
        gens.iter().map(|g| (g.number, g)).collect();
    for entry in &mut entries {
        if let Some(g) = gen_map.get(&entry.version) {
            entry.current = g.current;
            entry.store_path = g.store_path.clone();
            entry.link_path = Some(g.link_path.clone());
        }
    }

    Ok((entries, raw))
}

pub fn profile_diff_closures(profile_path: &Path) -> Result<String, String> {
    let (fmt, issues) = detect_profile_format(profile_path);
    if fmt == ProfileFormat::Uninitialized {
        return Ok("(Profile is not initialized yet — no generations to compare.)".into());
    }
    if fmt == ProfileFormat::LegacyNixEnv {
        return Err(issues.join(" "));
    }

    let out = nix_profile_cmd("diff-closures", profile_path)
        .output()
        .map_err(|e| format!("failed to execute `nix profile diff-closures`: {}", e))?;
    if !out.status.success() {
        let stderr = strip_ansi_codes(&String::from_utf8_lossy(&out.stderr))
            .trim()
            .to_string();
        return Err(if stderr.is_empty() {
            "nix profile diff-closures failed".into()
        } else {
            stderr
        });
    }
    let text = strip_ansi_codes(&String::from_utf8_lossy(&out.stdout))
        .trim()
        .to_string();
    Ok(if text.is_empty() {
        "(No closure differences recorded across existing profile generations.)".into()
    } else {
        text
    })
}

pub fn profile_diff_closures_structured(
    profile_path: &Path,
) -> Result<(Vec<ClosureDiffSection>, String), String> {
    let raw = profile_diff_closures(profile_path)?;
    let sections = parse_diff_closures_output(&raw);
    Ok((sections, raw))
}

// ── Profile & Generation Discovery ──────────────────────────────────────────

pub fn is_generation_link_name(name: &str) -> Option<(&str, u64)> {
    let without_suffix = name.strip_suffix("-link")?;
    let (base, num_str) = without_suffix.rsplit_once('-')?;
    if base.is_empty() || num_str.is_empty() || !num_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let num = num_str.parse::<u64>().ok()?;
    Some((base, num))
}

fn active_profile_target_path(active_link: Option<&Path>) -> Option<PathBuf> {
    let link = active_link?;
    let target = fs::read_link(link).ok()?;
    let resolved = if target.is_absolute() {
        target
    } else {
        link.parent().unwrap_or_else(|| Path::new("/")).join(target)
    };
    Some(resolved)
}

pub fn list_profile_generations(profile_path: &Path) -> Vec<NixProfileGeneration> {
    let Some(parent) = profile_path.parent() else {
        return Vec::new();
    };
    let Some(profile_name) = profile_path.file_name().and_then(|s| s.to_str()) else {
        return Vec::new();
    };

    let current_target_name = fs::read_link(profile_path)
        .ok()
        .and_then(|pb| {
            pb.file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default();

    let mut gens = Vec::new();
    let Ok(entries) = fs::read_dir(parent) else {
        return gens;
    };
    for entry in entries.flatten() {
        let Ok(fname) = entry.file_name().into_string() else {
            continue;
        };
        if let Some((base, num)) = is_generation_link_name(&fname) {
            if base != profile_name {
                continue;
            }
            let link_path = entry.path();
            let store_path = fs::read_link(&link_path)
                .ok()
                .map(|pb| pb.display().to_string())
                .unwrap_or_default();
            let secs = fs::symlink_metadata(&link_path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let pkg_count = if link_path.join("manifest.json").is_file() {
                fs::read_to_string(link_path.join("manifest.json"))
                    .ok()
                    .and_then(|raw| parse_profile_manifest_json(&raw).ok())
                    .map(|(_, pkgs)| pkgs.len())
                    .unwrap_or(0)
            } else {
                0
            };
            gens.push(NixProfileGeneration {
                number: num,
                link_path,
                store_path,
                created_utc: format_unix_timestamp_utc(secs),
                current: fname == current_target_name,
                package_count: pkg_count,
            });
        }
    }
    gens.sort_by_key(|g| g.number);
    gens
}

pub fn inspect_profile_summary(path: &Path, active_target: Option<&Path>) -> NixProfileSummary {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("profile")
        .to_string();
    let (format, issues) = detect_profile_format(path);
    let target_store_path = fs::canonicalize(path)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| {
            fs::read_link(path)
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        });
    let gens = list_profile_generations(path);
    let current_generation = gens
        .iter()
        .find(|g| g.current)
        .map(|g| g.number)
        .or_else(|| {
            fs::read_link(path).ok().and_then(|pb| {
                pb.file_name()
                    .and_then(|s| s.to_str())
                    .and_then(is_generation_link_name)
                    .map(|(_, n)| n)
            })
        });
    let package_count = if matches!(
        format,
        ProfileFormat::NixProfileV3 | ProfileFormat::NixProfileV2
    ) {
        fs::read_to_string(path.join("manifest.json"))
            .ok()
            .and_then(|raw| parse_profile_manifest_json(&raw).ok())
            .map(|(_, pkgs)| pkgs.len())
            .unwrap_or(0)
    } else {
        0
    };
    let secs = fs::symlink_metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let is_active = active_target.is_some_and(|at| {
        at == path
            || (at.file_name() == path.file_name() && at.parent() == path.parent())
            || (fs::canonicalize(at).ok().is_some()
                && fs::canonicalize(at).ok() == fs::canonicalize(path).ok())
    });

    NixProfileSummary {
        name,
        path: path.to_path_buf(),
        target_store_path,
        current_generation,
        generation_count: gens.len(),
        package_count,
        is_active,
        format,
        modified_utc: if secs > 0 {
            format_unix_timestamp_utc(secs)
        } else {
            "—".into()
        },
        issues,
    }
}

pub fn discover_nix_profiles_in(
    profiles_dir: &Path,
    active_link: Option<&Path>,
) -> Vec<NixProfileSummary> {
    let active_target = active_profile_target_path(active_link);
    let mut out = Vec::new();
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();

    if let Ok(entries) = fs::read_dir(profiles_dir) {
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') || is_generation_link_name(&name).is_some() {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.file_type().is_symlink() && !meta.file_type().is_dir() {
                continue;
            }
            seen.insert(path.clone());
            out.push(inspect_profile_summary(&path, active_target.as_deref()));
        }
    }

    // Always ensure the user's default profile (`profile`) is listed even before initialization
    let default_path = active_target
        .clone()
        .filter(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| is_generation_link_name(n).is_none())
        })
        .unwrap_or_else(|| profiles_dir.join("profile"));
    if !seen.contains(&default_path) && out.is_empty() {
        let mut def = inspect_profile_summary(&default_path, active_target.as_deref());
        def.is_active = true;
        out.push(def);
    }

    out.sort_by(|a, b| {
        b.is_active
            .cmp(&a.is_active)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

pub fn discover_nix_profiles() -> Vec<NixProfileSummary> {
    let dir = resolve_profiles_dir();
    let active_link = resolve_active_profile_link();
    discover_nix_profiles_in(&dir, active_link.as_deref())
}

// ── Official `nix profile` Mutating Operations ──────────────────────────────

fn ensure_profile_compatible(profile_path: &Path, require_exists: bool) -> Result<(), String> {
    let _ = validate_custom_profile_path(&profile_path.display().to_string())?;
    let (fmt, issues) = detect_profile_format(profile_path);
    if fmt == ProfileFormat::LegacyNixEnv {
        return Err(format!(
            "Profile '{}' uses the legacy `nix-env` format (manifest.nix), which is incompatible with `nix profile`. \
             Use a separate profile path (e.g. ~/.local/state/nix/profiles/profile) or migrate away from nix-env first.",
            profile_path.display()
        ));
    }
    if require_exists && fmt == ProfileFormat::Uninitialized {
        return Err(format!(
            "Profile '{}' has not been initialized yet. Add a package first to create generation 1.",
            profile_path.display()
        ));
    }
    if require_exists && fmt == ProfileFormat::Broken && !issues.is_empty() {
        // Note: rollback can still recover a broken symlink if older generation links exist,
        // so callers that allow recovery can handle Broken directly.
        return Err(issues.join(" "));
    }
    Ok(())
}

/// Executes `nix profile add [--profile <path>] [--priority <N>] <installables...>`.
/// Works seamlessly on both existing profiles and brand-new uninitialized profile paths.
pub fn profile_add_packages(
    cfg: &AppConfig,
    profile_path: &Path,
    raw_installables: &str,
    priority: Option<i64>,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    ensure_profile_compatible(profile_path, false)?;
    let installables = parse_installable_list(raw_installables)?;

    if cfg.dry_run.value {
        let msg = format!(
            "[Simulation Mode] Would run: nix profile add --profile {}{} {}",
            profile_path.display(),
            priority
                .map(|p| format!(" --priority {}", p))
                .unwrap_or_default(),
            installables.join(" ")
        );
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: msg.clone(),
            log_line: Some(msg.clone()),
        });
        return Ok(msg);
    }

    if let Some(parent) = profile_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {}", parent.display(), e))?;
    }

    let mut cmd = nix_profile_cmd("add", profile_path);
    if let Some(prio) = priority {
        cmd.args(["--priority", &prio.to_string()]);
    }
    for inst in &installables {
        cmd.arg(inst);
    }

    run_streaming_command(&mut cmd, "nix profile add", 10, 100, on_progress)
        .map_err(|(err, recent)| format_streaming_err(&err, &recent))?;
    Ok(format!(
        "Added {} to profile '{}'",
        installables.join(", "),
        profile_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("profile")
    ))
}

pub fn profile_add_package(
    cfg: &AppConfig,
    profile_path: &Path,
    raw_installable: &str,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    profile_add_packages(cfg, profile_path, raw_installable, None, on_progress)
}

/// Executes `nix profile remove --profile <path> <element>` (or `--all`).
pub fn profile_remove_package(
    cfg: &AppConfig,
    profile_path: &Path,
    element: &str,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    ensure_profile_compatible(profile_path, true)?;
    let clean_el = validate_element_name(element)?;

    if cfg.dry_run.value {
        let msg = format!(
            "[Simulation Mode] Would run: nix profile remove --profile {} {}",
            profile_path.display(),
            clean_el
        );
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: msg.clone(),
            log_line: Some(msg.clone()),
        });
        return Ok(msg);
    }

    let mut cmd = nix_profile_cmd("remove", profile_path);
    cmd.arg(&clean_el);
    run_streaming_command(&mut cmd, "nix profile remove", 10, 100, on_progress)
        .map_err(|(err, recent)| format_streaming_err(&err, &recent))?;
    Ok(format!("Removed '{}' from Nix profile", clean_el))
}

/// Executes `nix profile upgrade --profile <path> [<element> | --all]`.
pub fn profile_upgrade_packages(
    cfg: &AppConfig,
    profile_path: &Path,
    element: Option<&str>,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    ensure_profile_compatible(profile_path, true)?;
    let clean_el = match element {
        Some(e) => Some(validate_element_name(e)?),
        None => None,
    };

    if cfg.dry_run.value {
        let msg = match &clean_el {
            Some(el) => format!(
                "[Simulation Mode] Would run: nix profile upgrade --profile {} {}",
                profile_path.display(),
                el
            ),
            None => format!(
                "[Simulation Mode] Would run: nix profile upgrade --profile {} --all",
                profile_path.display()
            ),
        };
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: msg.clone(),
            log_line: Some(msg.clone()),
        });
        return Ok(msg);
    }

    let mut cmd = nix_profile_cmd("upgrade", profile_path);
    match &clean_el {
        Some(el) => {
            cmd.arg(el);
        }
        None => {
            cmd.arg("--all");
        }
    }
    run_streaming_command(&mut cmd, "nix profile upgrade", 10, 100, on_progress)
        .map_err(|(err, recent)| format_streaming_err(&err, &recent))?;
    Ok(match clean_el {
        Some(el) => format!("Upgraded '{}' in Nix profile", el),
        None => "Upgraded all unlocked packages in Nix profile".into(),
    })
}

/// Executes `nix profile rollback --profile <path> [--to <N>]`.
pub fn profile_rollback(
    cfg: &AppConfig,
    profile_path: &Path,
    target_gen: Option<u64>,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    let _ = validate_custom_profile_path(&profile_path.display().to_string())?;
    let (fmt, _) = detect_profile_format(profile_path);
    if fmt == ProfileFormat::LegacyNixEnv {
        return Err("Cannot run `nix profile rollback` on a legacy `nix-env` profile.".into());
    }
    if fmt == ProfileFormat::Uninitialized {
        return Err("Profile is not initialized yet — no previous generation exists.".into());
    }
    if let Some(g) = target_gen {
        if g == 0 {
            return Err("Generation number must be positive.".into());
        }
    }

    if cfg.dry_run.value {
        let msg = match target_gen {
            Some(g) => format!(
                "[Simulation Mode] Would run: nix profile rollback --profile {} --to {}",
                profile_path.display(),
                g
            ),
            None => format!(
                "[Simulation Mode] Would run: nix profile rollback --profile {}",
                profile_path.display()
            ),
        };
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: msg.clone(),
            log_line: Some(msg.clone()),
        });
        return Ok(msg);
    }

    let mut cmd = nix_profile_cmd("rollback", profile_path);
    if let Some(g) = target_gen {
        cmd.args(["--to", &g.to_string()]);
    }
    run_streaming_command(&mut cmd, "nix profile rollback", 10, 100, on_progress)
        .map_err(|(err, recent)| format_streaming_err(&err, &recent))?;
    Ok(match target_gen {
        Some(g) => format!("Switched profile to generation {}", g),
        None => "Rolled back profile to previous generation".into(),
    })
}

/// Executes `nix profile wipe-history --profile <path> [--older-than <Nd>]`.
pub fn profile_wipe_history(
    cfg: &AppConfig,
    profile_path: &Path,
    older_than: Option<&str>,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    ensure_profile_compatible(profile_path, true)?;
    let dur_opt = match older_than.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let valid = raw
                .strip_suffix('d')
                .and_then(|n| n.parse::<u32>().ok())
                .is_some_and(|n| n >= 1);
            if !valid {
                return Err(
                    "Invalid age: expected '<positive-integer>d' (e.g. 7d, 14d, 30d) or leave blank to remove all non-current generations."
                        .into(),
                );
            }
            Some(raw.to_string())
        }
        None => None,
    };

    if cfg.dry_run.value {
        let msg = match &dur_opt {
            Some(d) => format!(
                "[Simulation Mode] Would run: nix profile wipe-history --profile {} --older-than {}",
                profile_path.display(),
                d
            ),
            None => format!(
                "[Simulation Mode] Would run: nix profile wipe-history --profile {}",
                profile_path.display()
            ),
        };
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: msg.clone(),
            log_line: Some(msg.clone()),
        });
        return Ok(msg);
    }

    let mut cmd = nix_profile_cmd("wipe-history", profile_path);
    if let Some(d) = &dur_opt {
        cmd.args(["--older-than", d]);
    }
    run_streaming_command(&mut cmd, "nix profile wipe-history", 10, 100, on_progress)
        .map_err(|(err, recent)| format_streaming_err(&err, &recent))?;
    Ok(match dur_opt {
        Some(d) => format!(
            "Removed non-current profile generations older than {} (current generation preserved).",
            d
        ),
        None => {
            "Removed all non-current profile generations (current generation preserved).".into()
        }
    })
}

pub fn inspect_store_dependencies(store_path: &str) -> Result<Vec<String>, String> {
    let trimmed = store_path.trim();
    if !trimmed.starts_with("/nix/store/") || !Path::new(trimmed).exists() {
        return Err("Store path must exist under /nix/store/.".into());
    }
    let out = Command::new("nix-store")
        .stdin(Stdio::null())
        .args(["-q", "--references"])
        .arg(trimmed)
        .output()
        .map_err(|e| format!("failed to run nix-store -q --references: {}", e))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "nix-store query failed".into()
        } else {
            stderr
        });
    }
    let mut deps: BTreeSet<String> = BTreeSet::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let p = line.trim();
        if p.is_empty() || p == trimmed {
            continue;
        }
        let label = Path::new(p)
            .file_name()
            .and_then(|s| s.to_str())
            .map(|b| {
                if b.len() > 33 && b.as_bytes().get(32) == Some(&b'-') {
                    b[33..].to_string()
                } else {
                    b.to_string()
                }
            })
            .unwrap_or_else(|| p.to_string());
        deps.insert(label);
    }
    Ok(deps.into_iter().collect())
}

// ── Environment, Diagnostics & Snapshot Collection ──────────────────────────

pub fn read_nix_environment_info() -> NixEnvironmentInfo {
    let nix_out = Command::new("nix").arg("--version").output().ok();
    let nix_available = nix_out.as_ref().is_some_and(|o| o.status.success());
    let nix_version = nix_out
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unavailable".into());

    let profiles_dir = resolve_profiles_dir();
    let default_profile_path = resolve_default_profile_path();
    let active_link_path = resolve_active_profile_link();
    let active_link_target = active_link_path
        .as_ref()
        .and_then(|p| fs::read_link(p).ok())
        .map(|t| t.display().to_string());

    let daemon_socket_present = Path::new("/nix/var/nix/daemon-socket/socket").exists();
    let nix_conf = fs::read_to_string("/etc/nix/nix.conf").unwrap_or_default();
    let flakes_enabled = nix_conf.contains("flakes") || nix_available;

    NixEnvironmentInfo {
        nix_version,
        nix_available,
        profiles_dir,
        default_profile_path,
        active_link_path,
        active_link_target,
        daemon_socket_present,
        flakes_enabled,
    }
}

pub fn audit_nix_profiles_in(profiles_dir: &Path, active_link: Option<&Path>) -> Vec<CheckItem> {
    let profiles = discover_nix_profiles_in(profiles_dir, active_link);
    audit_nix_profiles_with(profiles_dir, active_link, &profiles)
}

fn audit_nix_profiles_with(
    profiles_dir: &Path,
    active_link: Option<&Path>,
    profiles: &[NixProfileSummary],
) -> Vec<CheckItem> {
    let mut checks = Vec::new();
    let daemon_ok = Path::new("/nix/var/nix/daemon-socket/socket").exists();
    checks.push(CheckItem {
        category: "nix_profiles",
        name: "nix_daemon_socket".into(),
        status: if daemon_ok { "ok" } else { "warn" },
        detail: if daemon_ok {
            "Nix multi-user daemon socket active at /nix/var/nix/daemon-socket/socket".into()
        } else {
            "Nix daemon socket not detected (running single-user or sandboxed)".into()
        },
    });

    if let Some(link) = active_link {
        match fs::symlink_metadata(link) {
            Ok(_) if link.exists() => {
                let target = fs::read_link(link)
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                checks.push(CheckItem {
                    category: "nix_profiles",
                    name: "active_nix_profile_link".into(),
                    status: "ok",
                    detail: format!("{} -> {}", link.display(), target),
                });
            }
            Ok(_) => checks.push(CheckItem {
                category: "nix_profiles",
                name: "active_nix_profile_link".into(),
                status: "fail",
                detail: format!(
                    "{} is a broken symlink — inspect or roll back the target profile",
                    link.display()
                ),
            }),
            Err(_) => checks.push(CheckItem {
                category: "nix_profiles",
                name: "active_nix_profile_link".into(),
                status: "ok",
                detail: format!(
                    "No {} symlink created yet (will be created when adding your first package)",
                    link.display()
                ),
            }),
        }
    }

    let broken: Vec<String> = profiles
        .iter()
        .filter(|p| p.format == ProfileFormat::Broken)
        .map(|p| p.name.clone())
        .collect();
    let legacy: Vec<String> = profiles
        .iter()
        .filter(|p| p.format == ProfileFormat::LegacyNixEnv)
        .map(|p| p.name.clone())
        .collect();

    if !broken.is_empty() {
        checks.push(CheckItem {
            category: "nix_profiles",
            name: "nix_profile_consistency".into(),
            status: "fail",
            detail: format!("Broken Nix profile(s): {}", broken.join(", ")),
        });
    } else if !legacy.is_empty() {
        checks.push(CheckItem {
            category: "nix_profiles",
            name: "nix_profile_consistency".into(),
            status: "warn",
            detail: format!(
                "Legacy nix-env profile(s) detected ({}); incompatible with `nix profile`",
                legacy.join(", ")
            ),
        });
    } else {
        checks.push(CheckItem {
            category: "nix_profiles",
            name: "nix_profile_consistency".into(),
            status: "ok",
            detail: format!(
                "{} user Nix profile(s) verified under {}",
                profiles.len(),
                profiles_dir.display()
            ),
        });
    }

    checks
}

pub fn audit_nix_profiles() -> Vec<CheckItem> {
    let dir = resolve_profiles_dir();
    let link = resolve_active_profile_link();
    audit_nix_profiles_in(&dir, link.as_deref())
}

pub fn collect_nix_profiles_snapshot(selected_path_hint: Option<&Path>) -> NixProfilesSnapshot {
    let env_info = read_nix_environment_info();
    let mut profiles =
        discover_nix_profiles_in(&env_info.profiles_dir, env_info.active_link_path.as_deref());

    let selected_path = match selected_path_hint {
        Some(hint) if !hint.as_os_str().is_empty() => {
            if !profiles.iter().any(|p| p.path == hint) {
                let active_t = active_profile_target_path(env_info.active_link_path.as_deref());
                profiles.push(inspect_profile_summary(hint, active_t.as_deref()));
            }
            hint.to_path_buf()
        }
        _ => profiles
            .iter()
            .find(|p| p.is_active)
            .or_else(|| profiles.first())
            .map(|p| p.path.clone())
            .unwrap_or_else(|| env_info.default_profile_path.clone()),
    };

    let selected_name = selected_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("profile")
        .to_string();

    let (selected_format, fmt_issues) = detect_profile_format(&selected_path);
    let generations = list_profile_generations(&selected_path);

    let mut selected_error: Option<String> = if !fmt_issues.is_empty() {
        Some(fmt_issues.join(" "))
    } else {
        None
    };

    let packages = match list_profile_packages(&selected_path) {
        Ok(pkgs) => pkgs,
        Err(e) => {
            if selected_error.is_none() {
                selected_error = Some(e);
            }
            Vec::new()
        }
    };

    let (history, history_raw) = match profile_history(&selected_path) {
        Ok(res) => res,
        Err(e) => {
            if selected_error.is_none() {
                selected_error = Some(e);
            }
            (Vec::new(), String::new())
        }
    };

    let (closure_diffs, closure_diff_raw) =
        profile_diff_closures_structured(&selected_path).unwrap_or_default();

    let diagnostics = audit_nix_profiles_with(
        &env_info.profiles_dir,
        env_info.active_link_path.as_deref(),
        &profiles,
    );

    NixProfilesSnapshot {
        env_info,
        profiles,
        selected_path,
        selected_name,
        selected_format,
        selected_error,
        packages,
        generations,
        history,
        history_raw,
        closure_diffs,
        closure_diff_raw,
        diagnostics,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileConflict {
    pub kind: &'static str,
    pub package: String,
    pub detail: String,
}

/// Extracts the canonical nixpkgs attribute name from a profile package across any system architecture,
/// falling back to `element_name` when `attr_path` is empty or points to a generic `default` output.
pub fn promote_attr_from_profile_pkg(pkg: &NixProfilePackage) -> String {
    let stripped = pkg
        .attr_path
        .strip_prefix("legacyPackages.")
        .or_else(|| pkg.attr_path.strip_prefix("packages."))
        .and_then(|rest| rest.split_once('.').map(|(_, attr)| attr))
        .filter(|a| !a.is_empty() && *a != "default");
    stripped.unwrap_or(&pkg.element_name).to_string()
}

/// Checks whether a Nix profile element corresponds to a declared `extraPackages` attribute
/// using dot-segment boundaries so partial suffix names (e.g. `git` vs `lazygit`) never false-match.
pub fn profile_pkg_matches_declared_attr(pkg: &NixProfilePackage, attr: &str) -> bool {
    let attr = attr.trim();
    if attr.is_empty() {
        return false;
    }
    let attr_leaf = attr.rsplit('.').next().unwrap_or(attr);
    let p_leaf = pkg.attr_path.rsplit('.').next().unwrap_or("");
    let attr_suffix = format!(".{}", attr);
    let leaf_allowed = attr_leaf != "default" && p_leaf != "default";

    pkg.element_name == attr
        || pkg.attr_path == attr
        || pkg.attr_path.ends_with(&attr_suffix)
        || (leaf_allowed
            && (pkg.element_name == attr_leaf || (!p_leaf.is_empty() && p_leaf == attr_leaf)))
}

pub fn detect_profile_package_conflicts(
    profile_pkgs: &[NixProfilePackage],
    declared_manifest_pkgs: &[String],
) -> Vec<ProfileConflict> {
    let mut out = Vec::new();
    let mut by_leaf: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for p in profile_pkgs {
        let leaf = p
            .attr_path
            .rsplit('.')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(&p.element_name)
            .to_string();
        by_leaf
            .entry(leaf)
            .or_default()
            .push(p.element_name.clone());

        if let Some(decl) = declared_manifest_pkgs
            .iter()
            .find(|attr| profile_pkg_matches_declared_attr(p, attr))
        {
            out.push(ProfileConflict {
                kind: "manifest_overlap",
                package: p.element_name.clone(),
                detail: format!(
                    "Also declared in manifest.json extraPackages ('{}'); prefer keeping it in one place.",
                    decl
                ),
            });
        }
    }

    for (leaf, elems) in by_leaf {
        if elems.len() > 1 {
            out.push(ProfileConflict {
                kind: "duplicate_profile_entry",
                package: elems.join(", "),
                detail: format!(
                    "Multiple elements in this profile provide '{}' ({}); binary collisions or priority shadowing may occur.",
                    leaf,
                    elems.join(", ")
                ),
            });
        }
    }

    out
}

fn format_streaming_err(err: &str, recent: &[String]) -> String {
    let clean_recent: Vec<String> = recent
        .iter()
        .map(|l| strip_ansi_codes(l))
        .filter(|l| !l.trim().is_empty())
        .collect();
    if clean_recent.is_empty() {
        err.to_string()
    } else {
        format!("{}\n{}", err, clean_recent.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn test_profile_validators_and_installable_parsing() {
        assert_eq!(validate_profile_name("dev-rust_01").unwrap(), "dev-rust_01");
        assert!(validate_profile_name("").is_err());
        assert!(validate_profile_name("-bad").is_err());
        assert!(validate_profile_name("system").is_err());
        assert!(validate_profile_name("foo-link").is_err());
        assert!(validate_profile_name("bad/name").is_err());

        assert_eq!(
            resolve_installable_spec("ripgrep").unwrap(),
            "nixpkgs#ripgrep"
        );
        assert_eq!(
            resolve_installable_spec("kdePackages.okular").unwrap(),
            "nixpkgs#kdePackages.okular"
        );
        assert_eq!(
            resolve_installable_spec("github:NixOS/nixpkgs#hello").unwrap(),
            "github:NixOS/nixpkgs#hello"
        );
        assert_eq!(
            parse_installable_list("ripgrep, nixpkgs#jq fd").unwrap(),
            vec!["nixpkgs#ripgrep", "nixpkgs#jq", "nixpkgs#fd"]
        );
        assert!(resolve_installable_spec("ripgrep;rm").is_err());
        assert!(resolve_installable_spec("--flag").is_err());
        assert!(validate_custom_profile_path("/nix/var/nix/profiles/system").is_err());
        assert!(validate_custom_profile_path("/tmp/profile-1-link").is_err());
        assert!(validate_custom_profile_path("/tmp/my-profile").is_ok());

        assert!(is_unlocked_flake_url(
            "flake:nixpkgs",
            "github:NixOS/nixpkgs/abc?narHash=sha256-x"
        ));
        assert!(!is_unlocked_flake_url(
            "github:NixOS/nixpkgs/13d0c311e3ae923a00f734b43fd1d35b47d8943a",
            ""
        ));
        assert!(!is_unlocked_flake_url("", ""));

        assert_eq!(
            extract_version_from_store_path(
                "/nix/store/dairjlh6s3g7gjr3qy7sd7pfl5697kgs-antigravity-hub-2.35.2"
            ),
            "2.35.2"
        );
    }

    #[test]
    fn test_parse_history_and_diff_closures_outputs() {
        let hist_raw = "\
\x1b[1mVersion 1\x1b[0m (2026-11-26):
  flake:nixpkgs#legacyPackages.x86_64-linux.hello: ∅ -> 2.12.1

Version 2 (2026-11-27) <- 1:
  flake:nixpkgs#legacyPackages.x86_64-linux.hello: 2.12.1 -> 2.12.2
  flake:nixpkgs#legacyPackages.x86_64-linux.jq: ∅ -> 1.7.1

Version 3 (2026-11-27) <- 2:
  flake:nixpkgs#legacyPackages.x86_64-linux.hello: 2.12.2 -> ∅
";
        let entries = parse_profile_history_output(hist_raw);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].version, 1);
        assert_eq!(entries[0].date, "2026-11-26");
        assert_eq!(entries[0].previous_version, None);
        assert_eq!(entries[0].changes.len(), 1);
        assert_eq!(entries[0].changes[0].kind, HistoryChangeKind::Added);

        assert_eq!(entries[1].version, 2);
        assert_eq!(entries[1].previous_version, Some(1));
        assert_eq!(entries[1].changes.len(), 2);
        assert_eq!(entries[1].changes[0].kind, HistoryChangeKind::Changed);
        assert_eq!(entries[1].changes[1].kind, HistoryChangeKind::Added);

        assert_eq!(entries[2].version, 3);
        assert_eq!(entries[2].changes[0].kind, HistoryChangeKind::Removed);

        let diff_raw = "\
Version 1 -> 2:
  jq: ∅ → 1.7.1, +512.0 KiB
  hello: 2.12.1 → 2.12.2, +4.2 KiB

Version 2 -> 3:
  hello: 2.12.2 → ∅, -120.5 KiB
";
        let sections = parse_diff_closures_output(diff_raw);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].from_version, 1);
        assert_eq!(sections[0].to_version, 2);
        assert_eq!(sections[0].lines.len(), 2);
        assert_eq!(sections[1].from_version, 2);
        assert_eq!(sections[1].to_version, 3);
    }

    #[test]
    fn test_detect_formats_including_legacy_broken_and_uninitialized() {
        let dir = env::temp_dir().join(format!("strata-nixprof-fmt-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // Uninitialized
        let missing = dir.join("missing");
        assert_eq!(
            detect_profile_format(&missing).0,
            ProfileFormat::Uninitialized
        );

        // Broken symlink
        let broken = dir.join("broken");
        symlink("/nonexistent/store/path", &broken).unwrap();
        assert_eq!(detect_profile_format(&broken).0, ProfileFormat::Broken);

        // Legacy nix-env profile
        let legacy_store = dir.join("legacy-store");
        fs::create_dir_all(&legacy_store).unwrap();
        fs::write(legacy_store.join("manifest.nix"), "[]\n").unwrap();
        let legacy = dir.join("legacy");
        symlink(&legacy_store, &legacy).unwrap();
        assert_eq!(
            detect_profile_format(&legacy).0,
            ProfileFormat::LegacyNixEnv
        );
        assert!(!ProfileFormat::LegacyNixEnv.is_compatible_with_nix_profile());

        // V3 nix profile (real Nix requires originalUrl + url + attrPath together for flake source)
        let v3_store = dir.join("v3-store");
        fs::create_dir_all(&v3_store).unwrap();
        fs::write(
            v3_store.join("manifest.json"),
            r#"{"version":3,"elements":{"git":{"active":true,"attrPath":"legacyPackages.x86_64-linux.git","originalUrl":"flake:nixpkgs","url":"github:NixOS/nixpkgs/13d0c311e3ae923a00f734b43fd1d35b47d8943a?narHash=sha256-47DEQpj8HBSa+/TImW%2B5JCeuQeRkm5NMpJWZG3hSuFU%3D","storePaths":["/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-git-2.47.0"]}}}"#,
        )
        .unwrap();
        let v3 = dir.join("profile");
        symlink(&v3_store, dir.join("profile-1-link")).unwrap();
        symlink("profile-1-link", &v3).unwrap();
        assert_eq!(detect_profile_format(&v3).0, ProfileFormat::NixProfileV3);
        let pkgs = list_profile_packages(&v3).unwrap();
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].element_name, "git");
        assert!(pkgs[0].upgradable);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_live_nix_profile_full_cli_lifecycle() {
        // Only run live CLI lifecycle when multi-user nix-daemon is reachable (skipped inside pure Nix build sandbox)
        if !Path::new("/nix/var/nix/daemon-socket/socket").exists() {
            return;
        }
        let find_store_dir = |needle: &str| -> Option<String> {
            fs::read_dir("/nix/store").ok()?.flatten().find_map(|e| {
                let name = e.file_name().into_string().ok()?;
                if name.contains(needle)
                    && !name.ends_with(".drv")
                    && e.path().is_dir()
                    && e.path().join("bin").is_dir()
                {
                    Some(e.path().display().to_string())
                } else {
                    None
                }
            })
        };
        let (Some(pkg_a), Some(pkg_b)) = (find_store_dir("-jq-"), find_store_dir("-file-")) else {
            return;
        };

        let dir = env::temp_dir().join(format!("strata-live-nixprof-e2e-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let prof = dir.join("e2e-profile");

        let cfg = crate::config::AppConfig::resolve_with_env(
            &crate::config::ConfigOverrides::default(),
            &std::collections::BTreeMap::new(),
        )
        .unwrap();

        // 1. Uninitialized state
        assert_eq!(detect_profile_format(&prof).0, ProfileFormat::Uninitialized);
        assert!(list_profile_packages(&prof).unwrap().is_empty());

        // 2. nix profile add -> Gen 1
        let mut noop = |_ev: ProgressEvent| {};
        profile_add_packages(&cfg, &prof, &pkg_a, None, &mut noop).expect("add pkg_a");
        assert_eq!(detect_profile_format(&prof).0, ProfileFormat::NixProfileV3);
        let pkgs1 = list_profile_packages(&prof).expect("list after gen 1");
        assert_eq!(pkgs1.len(), 1);

        // 3. nix profile add second package -> Gen 2
        profile_add_packages(&cfg, &prof, &pkg_b, None, &mut noop).expect("add pkg_b");
        let pkgs2 = list_profile_packages(&prof).expect("list after gen 2");
        assert_eq!(pkgs2.len(), 2);

        // 4. Generations & real `nix profile history`
        let gens = list_profile_generations(&prof);
        assert_eq!(gens.len(), 2);
        assert!(gens.iter().any(|g| g.number == 2 && g.current));

        let (hist, hist_raw) = profile_history(&prof).expect("nix profile history");
        assert!(
            hist.len() >= 2,
            "expected >= 2 history entries, got {:?} (raw: {})",
            hist,
            hist_raw
        );
        assert!(hist.iter().any(|h| h.version == 2 && !h.changes.is_empty()));

        // 5. Real `nix profile diff-closures` + full snapshot collector
        let (diff_sections, diff_raw) =
            profile_diff_closures_structured(&prof).expect("diff-closures");
        assert!(
            !diff_sections.is_empty(),
            "expected non-empty closure diff between gen 1 and gen 2 (raw: {})",
            diff_raw
        );
        let snap = collect_nix_profiles_snapshot(Some(&prof));
        assert_eq!(snap.packages.len(), 2);
        assert_eq!(snap.generations.len(), 2);
        assert!(snap.selected_error.is_none());

        // 6. Real `nix profile rollback --to 1` and back `--to 2`
        profile_rollback(&cfg, &prof, Some(1), &mut noop).expect("rollback to 1");
        assert_eq!(list_profile_packages(&prof).unwrap().len(), 1);
        assert!(list_profile_generations(&prof)
            .iter()
            .any(|g| g.number == 1 && g.current));

        profile_rollback(&cfg, &prof, Some(2), &mut noop).expect("rollback to 2");
        assert_eq!(list_profile_packages(&prof).unwrap().len(), 2);

        // 7. Real `nix profile remove <element>` -> Gen 3
        let remove_name = pkgs2[0].element_name.clone();
        profile_remove_package(&cfg, &prof, &remove_name, &mut noop).expect("remove element");
        let pkgs3 = list_profile_packages(&prof).unwrap();
        assert_eq!(pkgs3.len(), 1);
        assert!(!pkgs3.iter().any(|p| p.element_name == remove_name));

        // 8. Real `nix profile upgrade --all` (no-op on store paths, must succeed cleanly)
        profile_upgrade_packages(&cfg, &prof, None, &mut noop).expect("upgrade --all");

        // 9. Real `nix profile wipe-history`
        profile_wipe_history(&cfg, &prof, None, &mut noop).expect("wipe-history");
        let gens_after_wipe = list_profile_generations(&prof);
        assert_eq!(
            gens_after_wipe.len(),
            1,
            "only current generation should remain after wipe"
        );
        assert!(gens_after_wipe[0].current);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_promote_attr_and_overlap_boundary_matching() {
        let mk = |el: &str, attr: &str| NixProfilePackage {
            element_name: el.into(),
            attr_path: attr.into(),
            original_url: "flake:nixpkgs".into(),
            url: String::new(),
            store_paths: Vec::new(),
            version: String::new(),
            priority: 5,
            active: true,
            upgradable: true,
        };

        // Multi-arch attribute promotion & default fallback
        assert_eq!(
            promote_attr_from_profile_pkg(&mk("ripgrep", "legacyPackages.x86_64-linux.ripgrep")),
            "ripgrep"
        );
        assert_eq!(
            promote_attr_from_profile_pkg(&mk(
                "kate",
                "legacyPackages.aarch64-linux.kdePackages.kate"
            )),
            "kdePackages.kate"
        );
        assert_eq!(
            promote_attr_from_profile_pkg(&mk("mytool", "packages.x86_64-linux.default")),
            "mytool"
        );

        // Dot-segment boundary matching: `git` must NOT false-match `lazygit`
        let lazygit = mk("lazygit", "legacyPackages.x86_64-linux.lazygit");
        assert!(!profile_pkg_matches_declared_attr(&lazygit, "git"));
        assert!(profile_pkg_matches_declared_attr(&lazygit, "lazygit"));

        let kate = mk("kate", "legacyPackages.x86_64-linux.kdePackages.kate");
        assert!(profile_pkg_matches_declared_attr(&kate, "kdePackages.kate"));
        assert!(!profile_pkg_matches_declared_attr(&kate, "ate"));

        // Generic `default` flake outputs must not cross-match unrelated `foo.default`
        let default_a = mk("tool-a", "packages.x86_64-linux.default");
        assert!(!profile_pkg_matches_declared_attr(
            &default_a,
            "tool-b.default"
        ));
        assert!(profile_pkg_matches_declared_attr(&default_a, "tool-a"));
    }
}
