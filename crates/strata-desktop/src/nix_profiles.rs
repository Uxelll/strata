//! First-Class Nix Profile Management Engine.
//!
//! Provides safe discovery, inspection, creation, switching, deletion, package management,
//! generation history, rollback, closure diffing, dependency inspection, and diagnostics
//! over real Nix profiles (`~/.local/state/nix/profiles`, `~/.nix-profile`, `nix profile`).

use crate::config::AppConfig;
use crate::doctor::CheckItem;
use crate::json::JsonValue;
use crate::lifecycle::run_streaming_command;
use crate::lock::format_unix_timestamp_utc;
use crate::packages::escape_nix_string;
use crate::schema::is_valid_pkg_attr;
use crate::ProgressEvent;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileFormat {
    NixProfileV3,
    NixProfileV2,
    LegacyNixEnv,
    Empty,
    Broken,
}

impl ProfileFormat {
    pub fn label(self) -> &'static str {
        match self {
            ProfileFormat::NixProfileV3 => "V3 JSON",
            ProfileFormat::NixProfileV2 => "V2 JSON",
            ProfileFormat::LegacyNixEnv => "LEGACY",
            ProfileFormat::Empty => "EMPTY",
            ProfileFormat::Broken => "BROKEN",
        }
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
    pub profiles_dir: PathBuf,
    pub active_link_path: Option<PathBuf>,
    pub active_link_target: Option<String>,
    pub daemon_socket_present: bool,
    pub flakes_enabled: bool,
}

#[derive(Clone, Debug)]
pub struct NixProfilesSnapshot {
    pub env_info: NixEnvironmentInfo,
    pub profiles: Vec<NixProfileSummary>,
    pub selected_name: String,
    pub packages: Vec<NixProfilePackage>,
    pub generations: Vec<NixProfileGeneration>,
    pub diagnostics: Vec<CheckItem>,
}

// ── Path Resolution & Input Validation ──────────────────────────────────────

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
    if let Ok(xdg) = env::var("XDG_STATE_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            let xdg_link = PathBuf::from(trimmed).join("nix/profile");
            if fs::symlink_metadata(&xdg_link).is_ok() {
                return Some(xdg_link);
            }
        }
    }
    home_link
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
        return Err(
            "Profile name may contain only ASCII letters, digits, '-', or '_'.".into(),
        );
    }
    if trimmed == "system" || trimmed == "per-user" || trimmed.ends_with("-link") {
        return Err(format!(
            "Profile name '{}' is reserved or conflicts with generation link naming.",
            trimmed
        ));
    }
    Ok(trimmed.to_string())
}

pub fn validate_installable(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Specify a package attribute or flake installable (e.g. ripgrep or nixpkgs#jq).".into());
    }
    if trimmed.len() > 200 {
        return Err("Installable specification must be 200 characters or fewer.".into());
    }
    if trimmed.starts_with('-') {
        return Err("Installable specification cannot start with '-'.".into());
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("Installable specification cannot contain whitespace or control characters.".into());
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
            "Invalid package attribute '{}': use a nixpkgs attribute (e.g. 'ripgrep') or flake installable (e.g. 'nixpkgs#ripgrep').",
            clean
        ))
    }
}

pub fn validate_element_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 160 {
        return Err("Profile package element name must be 1..160 characters.".into());
    }
    if trimmed.starts_with('-')
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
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
    // Find the first `-<digit>` boundary separating pname from version
    let bytes = rest.as_bytes();
    for i in 0..bytes.len().saturating_sub(1) {
        if bytes[i] == b'-' && bytes[i + 1].is_ascii_digit() {
            return rest[i + 1..].to_string();
        }
    }
    String::new()
}

// ── Manifest Parsing & Listing ──────────────────────────────────────────────

fn parse_element_entry(
    default_name: String,
    obj: &JsonValue,
) -> Option<NixProfilePackage> {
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

    Some(NixProfilePackage {
        element_name,
        attr_path,
        original_url,
        url,
        store_paths,
        version,
        priority,
        active,
    })
}

pub fn parse_profile_manifest_json(raw: &str) -> Result<(ProfileFormat, Vec<NixProfilePackage>), String> {
    let doc = JsonValue::parse(raw)
        .map_err(|e| format!("invalid profile manifest.json: {}", e))?;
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

pub fn list_profile_packages(profile_path: &Path) -> Result<Vec<NixProfilePackage>, String> {
    if !profile_path.exists() {
        return Ok(Vec::new());
    }
    let manifest_json = profile_path.join("manifest.json");
    if manifest_json.is_file() {
        let raw = fs::read_to_string(&manifest_json)
            .map_err(|e| format!("failed to read {}: {}", manifest_json.display(), e))?;
        let (_, pkgs) = parse_profile_manifest_json(&raw)?;
        return Ok(pkgs);
    }

    let out = Command::new("nix")
        .args([
            "--extra-experimental-features",
            "nix-command flakes",
            "profile",
            "list",
            "--profile",
        ])
        .arg(profile_path)
        .arg("--json")
        .output()
        .map_err(|e| format!("failed to run nix profile list: {}", e))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "nix profile list failed".into()
        } else {
            stderr
        });
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (_, pkgs) = parse_profile_manifest_json(&stdout)?;
    Ok(pkgs)
}

// ── Profile & Generation Discovery ──────────────────────────────────────────

fn is_generation_link_name(name: &str) -> Option<(&str, u64)> {
    let without_suffix = name.strip_suffix("-link")?;
    let (base, num_str) = without_suffix.rsplit_once('-')?;
    if base.is_empty() || num_str.is_empty() || !num_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let num = num_str.parse::<u64>().ok()?;
    Some((base, num))
}

fn resolve_profile_target_name(link_target: &Path, profiles_dir: &Path) -> Option<String> {
    let resolved = if link_target.is_absolute() {
        link_target.to_path_buf()
    } else {
        link_target
            .parent()
            .map(|_| profiles_dir.join(link_target))
            .unwrap_or_else(|| link_target.to_path_buf())
    };
    if let (Ok(canon_res), Ok(canon_dir)) = (fs::canonicalize(&resolved), fs::canonicalize(profiles_dir)) {
        if let Ok(rel) = canon_res.strip_prefix(&canon_dir) {
            if let Some(first) = rel.components().next() {
                return Some(first.as_os_str().to_string_lossy().to_string());
            }
        }
    }
    link_target
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_string())
}

fn active_profile_name_in(profiles_dir: &Path, active_link: Option<&Path>) -> Option<String> {
    let link = active_link?;
    let target = fs::read_link(link).ok()?;
    let target_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_string());

    if let Some(ref tn) = target_name {
        if profiles_dir.join(tn).exists() || fs::symlink_metadata(profiles_dir.join(tn)).is_ok() {
            return Some(tn.clone());
        }
    }
    resolve_profile_target_name(&target, profiles_dir)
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
        .and_then(|pb| pb.file_name().and_then(|s| s.to_str()).map(|s| s.to_string()))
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
            let pkg_count = link_path
                .join("manifest.json")
                .is_file()
                .then(|| {
                    fs::read_to_string(link_path.join("manifest.json"))
                        .ok()
                        .and_then(|raw| parse_profile_manifest_json(&raw).ok())
                        .map(|(_, pkgs)| pkgs.len())
                        .unwrap_or(0)
                })
                .unwrap_or(0);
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

pub fn discover_nix_profiles_in(
    profiles_dir: &Path,
    active_link: Option<&Path>,
) -> Vec<NixProfileSummary> {
    let active_name = active_profile_name_in(profiles_dir, active_link);
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(profiles_dir) else {
        return out;
    };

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

        let mut issues = Vec::new();
        let target_store_path = fs::canonicalize(&path)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| {
                fs::read_link(&path)
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()
            });

        let gens = list_profile_generations(&path);
        let current_generation = gens
            .iter()
            .find(|g| g.current)
            .map(|g| g.number)
            .or_else(|| {
                fs::read_link(&path)
                    .ok()
                    .and_then(|pb| {
                        pb.file_name()
                            .and_then(|s| s.to_str())
                            .and_then(is_generation_link_name)
                            .map(|(_, n)| n)
                    })
            });

        let (format, package_count) = if !path.exists() {
            issues.push("Profile symlink target is missing or broken in /nix/store".into());
            (ProfileFormat::Broken, 0)
        } else if path.join("manifest.json").is_file() {
            match fs::read_to_string(path.join("manifest.json"))
                .ok()
                .and_then(|raw| parse_profile_manifest_json(&raw).ok())
            {
                Some((fmt, pkgs)) => {
                    if pkgs.is_empty() {
                        (ProfileFormat::Empty, 0)
                    } else {
                        (fmt, pkgs.len())
                    }
                }
                None => {
                    issues.push("Failed to parse profile manifest.json".into());
                    (ProfileFormat::Broken, 0)
                }
            }
        } else if path.join("manifest.nix").is_file() {
            (ProfileFormat::LegacyNixEnv, 0)
        } else {
            (ProfileFormat::Empty, 0)
        };

        let secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let is_active = active_name
            .as_deref()
            .map(|an| an == name)
            .unwrap_or_else(|| out.is_empty() && name == "profile");

        out.push(NixProfileSummary {
            name,
            path,
            target_store_path,
            current_generation,
            generation_count: gens.len(),
            package_count,
            is_active,
            format,
            modified_utc: format_unix_timestamp_utc(secs),
            issues,
        });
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

// ── Profile Mutations & Nix CLI Execution ───────────────────────────────────

pub fn create_nix_profile(
    cfg: &AppConfig,
    name: &str,
    initial_installable: Option<&str>,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    let clean_name = validate_profile_name(name)?;
    let profiles_dir = resolve_profiles_dir();
    let profile_path = profiles_dir.join(&clean_name);

    if fs::symlink_metadata(&profile_path).is_ok() {
        return Err(format!(
            "Nix profile '{}' already exists at {}.",
            clean_name,
            profile_path.display()
        ));
    }

    let installable_opt = match initial_installable.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(resolve_installable_spec(raw)?),
        None => None,
    };

    if cfg.dry_run.value {
        let msg = match &installable_opt {
            Some(inst) => format!(
                "[Simulation Mode] Would create Nix profile '{}' at {} with {}",
                clean_name,
                profile_path.display(),
                inst
            ),
            None => format!(
                "[Simulation Mode] Would create empty Nix profile '{}' at {}",
                clean_name,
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

    fs::create_dir_all(&profiles_dir)
        .map_err(|e| format!("failed to create {}: {}", profiles_dir.display(), e))?;

    if let Some(inst) = installable_opt {
        let mut cmd = Command::new("nix");
        cmd.args([
            "--extra-experimental-features",
            "nix-command flakes",
            "profile",
            "add",
            "--profile",
        ])
        .arg(&profile_path)
        .arg(&inst);
        run_streaming_command(&mut cmd, "Create Nix Profile", 10, 100, on_progress)
            .map_err(|(err, recent)| format_streaming_err(&err, &recent))?;
        return Ok(format!(
            "Created Nix profile '{}' with package {}",
            clean_name, inst
        ));
    }

    if !cfg.flake_dir.value.join("flake.nix").exists() {
        return Err(
            "Provide an initial package attribute (e.g. 'hello' or 'ripgrep') to initialize a new Nix profile without a local flake.nix."
                .into(),
        );
    }

    on_progress(ProgressEvent {
        percent: 25,
        phase: "Create Empty Profile".into(),
        detail: "Building empty Nix profile v3 derivation...".into(),
        log_line: Some(":: Building empty Nix profile v3 manifest".into()),
    });

    let esc_flake = escape_nix_string(&cfg.flake_dir.value.display().to_string());
    let expr = format!(
        "let flake = builtins.getFlake \"path:{}\"; pkgs = flake.nixosConfigurations.strata.pkgs; \
         in pkgs.runCommand \"strata-empty-nix-profile\" {{}} \
         \"mkdir -p $out; printf '{{\\\"elements\\\":{{}},\\\"version\\\":3}}\\n' > $out/manifest.json\"",
        esc_flake
    );
    let build_out = Command::new("nix")
        .args([
            "--extra-experimental-features",
            "nix-command flakes",
            "build",
            "--impure",
            "--no-link",
            "--print-out-paths",
            "--expr",
            &expr,
        ])
        .output()
        .map_err(|e| format!("failed to build empty Nix profile store path: {}", e))?;

    if !build_out.status.success() {
        let stderr = String::from_utf8_lossy(&build_out.stderr).trim().to_string();
        return Err(format!(
            "Failed to build empty Nix profile derivation: {}",
            stderr
        ));
    }
    let store_path = String::from_utf8_lossy(&build_out.stdout)
        .lines()
        .find(|l| l.trim().starts_with("/nix/store/"))
        .map(|l| l.trim().to_string())
        .ok_or_else(|| "nix build did not return a valid /nix/store path".to_string())?;

    let mut set_cmd = Command::new("nix-env");
    set_cmd
        .arg("-p")
        .arg(&profile_path)
        .args(["--set", &store_path]);
    run_streaming_command(&mut set_cmd, "Register Profile Generation", 60, 100, on_progress)
        .map_err(|(err, recent)| format_streaming_err(&err, &recent))?;

    Ok(format!(
        "Created empty Nix profile '{}' at {}",
        clean_name,
        profile_path.display()
    ))
}

pub fn switch_active_nix_profile_in(
    cfg: &AppConfig,
    profiles_dir: &Path,
    active_link: Option<&Path>,
    name: &str,
) -> Result<String, String> {
    let clean_name = validate_profile_name(name)?;
    let target = profiles_dir.join(&clean_name);
    if fs::symlink_metadata(&target).is_err() || !target.exists() {
        return Err(format!(
            "Nix profile '{}' does not exist or is broken at {}",
            clean_name,
            target.display()
        ));
    }
    let Some(link_path) = active_link else {
        return Err("Unable to determine user active Nix profile link path.".into());
    };

    if cfg.dry_run.value {
        return Ok(format!(
            "[Simulation Mode] Would point {} -> {}",
            link_path.display(),
            target.display()
        ));
    }

    if let Some(parent) = link_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {}", parent.display(), e))?;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = link_path.with_file_name(format!(".strata-profile-tmp-{}-{}", std::process::id(), nanos));
    let _ = fs::remove_file(&tmp);
    symlink(&target, &tmp)
        .map_err(|e| format!("failed to create temporary profile symlink: {}", e))?;
    if let Err(e) = fs::rename(&tmp, link_path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "failed to switch active profile symlink {}: {}",
            link_path.display(),
            e
        ));
    }
    Ok(format!(
        "Switched active Nix profile to '{}' ({})",
        clean_name,
        link_path.display()
    ))
}

pub fn switch_active_nix_profile(cfg: &AppConfig, name: &str) -> Result<String, String> {
    let dir = resolve_profiles_dir();
    let link = resolve_active_profile_link();
    switch_active_nix_profile_in(cfg, &dir, link.as_deref(), name)
}

pub fn delete_nix_profile_in(
    cfg: &AppConfig,
    profiles_dir: &Path,
    active_link: Option<&Path>,
    name: &str,
) -> Result<String, String> {
    let clean_name = validate_profile_name(name)?;
    let profiles = discover_nix_profiles_in(profiles_dir, active_link);
    let Some(found) = profiles.iter().find(|p| p.name == clean_name) else {
        return Err(format!("Nix profile '{}' was not found.", clean_name));
    };
    if found.is_active {
        return Err(format!(
            "Cannot delete active Nix profile '{}'. Switch to another profile first.",
            clean_name
        ));
    }

    if cfg.dry_run.value {
        return Ok(format!(
            "[Simulation Mode] Would delete Nix profile '{}' and {} generation link(s)",
            clean_name, found.generation_count
        ));
    }

    let mut removed = 0usize;
    if let Ok(entries) = fs::read_dir(profiles_dir) {
        for entry in entries.flatten() {
            let Ok(fname) = entry.file_name().into_string() else {
                continue;
            };
            let matches_profile = fname == clean_name
                || is_generation_link_name(&fname)
                    .is_some_and(|(base, _)| base == clean_name);
            if !matches_profile {
                continue;
            }
            let p = entry.path();
            let is_symlink = fs::symlink_metadata(&p)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);
            if !is_symlink {
                return Err(format!(
                    "Refusing to remove non-symlink entry '{}' inside profiles directory.",
                    p.display()
                ));
            }
            fs::remove_file(&p)
                .map_err(|e| format!("failed to remove {}: {}", p.display(), e))?;
            removed += 1;
        }
    }

    Ok(format!(
        "Deleted Nix profile '{}' ({} symlink(s) removed; run Nix GC to reclaim unreferenced store paths).",
        clean_name, removed
    ))
}

pub fn delete_nix_profile(cfg: &AppConfig, name: &str) -> Result<String, String> {
    let dir = resolve_profiles_dir();
    let link = resolve_active_profile_link();
    delete_nix_profile_in(cfg, &dir, link.as_deref(), name)
}

fn validate_profile_target_path(profile_path: &Path) -> Result<(), String> {
    let profiles_dir = resolve_profiles_dir();
    if !profile_path.starts_with(&profiles_dir) {
        return Err(format!(
            "Refusing operation outside user profiles directory {}",
            profiles_dir.display()
        ));
    }
    if fs::symlink_metadata(profile_path).is_err() {
        return Err(format!(
            "Nix profile '{}' does not exist.",
            profile_path.display()
        ));
    }
    Ok(())
}

pub fn profile_add_package(
    cfg: &AppConfig,
    profile_path: &Path,
    raw_installable: &str,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    validate_profile_target_path(profile_path)?;
    let installable = resolve_installable_spec(raw_installable)?;
    if cfg.dry_run.value {
        let msg = format!(
            "[Simulation Mode] Would install {} into profile {}",
            installable,
            profile_path.display()
        );
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: msg.clone(),
            log_line: Some(msg.clone()),
        });
        return Ok(msg);
    }

    let mut cmd = Command::new("nix");
    cmd.args([
        "--extra-experimental-features",
        "nix-command flakes",
        "profile",
        "add",
        "--profile",
    ])
    .arg(profile_path)
    .arg(&installable);
    run_streaming_command(&mut cmd, "Install Profile Package", 10, 100, on_progress)
        .map_err(|(err, recent)| format_streaming_err(&err, &recent))?;
    Ok(format!(
        "Installed '{}' into Nix profile {}",
        installable,
        profile_path.file_name().and_then(|s| s.to_str()).unwrap_or("")
    ))
}

pub fn profile_remove_package(
    cfg: &AppConfig,
    profile_path: &Path,
    element: &str,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    validate_profile_target_path(profile_path)?;
    let clean_el = validate_element_name(element)?;
    if cfg.dry_run.value {
        let msg = format!(
            "[Simulation Mode] Would remove '{}' from profile {}",
            clean_el,
            profile_path.display()
        );
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: msg.clone(),
            log_line: Some(msg.clone()),
        });
        return Ok(msg);
    }

    let mut cmd = Command::new("nix");
    cmd.args([
        "--extra-experimental-features",
        "nix-command flakes",
        "profile",
        "remove",
        "--profile",
    ])
    .arg(profile_path)
    .arg(&clean_el);
    run_streaming_command(&mut cmd, "Remove Profile Package", 10, 100, on_progress)
        .map_err(|(err, recent)| format_streaming_err(&err, &recent))?;
    Ok(format!("Removed '{}' from Nix profile", clean_el))
}

pub fn profile_upgrade_packages(
    cfg: &AppConfig,
    profile_path: &Path,
    element: Option<&str>,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    validate_profile_target_path(profile_path)?;
    let clean_el = match element {
        Some(e) => Some(validate_element_name(e)?),
        None => None,
    };
    if cfg.dry_run.value {
        let msg = match &clean_el {
            Some(el) => format!("[Simulation Mode] Would upgrade '{}' in profile", el),
            None => "[Simulation Mode] Would upgrade all unlocked packages in profile".into(),
        };
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: msg.clone(),
            log_line: Some(msg.clone()),
        });
        return Ok(msg);
    }

    let mut cmd = Command::new("nix");
    cmd.args([
        "--extra-experimental-features",
        "nix-command flakes",
        "profile",
        "upgrade",
        "--profile",
    ])
    .arg(profile_path);
    match &clean_el {
        Some(el) => {
            cmd.arg(el);
        }
        None => {
            cmd.arg("--all");
        }
    }
    run_streaming_command(&mut cmd, "Upgrade Profile Packages", 10, 100, on_progress)
        .map_err(|(err, recent)| format_streaming_err(&err, &recent))?;
    Ok(match clean_el {
        Some(el) => format!("Upgraded '{}' in Nix profile", el),
        None => "Upgraded unlocked packages in Nix profile".into(),
    })
}

pub fn profile_rollback(
    cfg: &AppConfig,
    profile_path: &Path,
    target_gen: Option<u64>,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    validate_profile_target_path(profile_path)?;
    if let Some(g) = target_gen {
        if g == 0 {
            return Err("Generation number must be positive.".into());
        }
    }
    if cfg.dry_run.value {
        let msg = match target_gen {
            Some(g) => format!("[Simulation Mode] Would roll back Nix profile to generation {}", g),
            None => "[Simulation Mode] Would roll back Nix profile to previous generation".into(),
        };
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: msg.clone(),
            log_line: Some(msg.clone()),
        });
        return Ok(msg);
    }

    let mut cmd = Command::new("nix");
    cmd.args([
        "--extra-experimental-features",
        "nix-command flakes",
        "profile",
        "rollback",
        "--profile",
    ])
    .arg(profile_path);
    if let Some(g) = target_gen {
        cmd.args(["--to", &g.to_string()]);
    }
    run_streaming_command(&mut cmd, "Rollback Nix Profile", 10, 100, on_progress)
        .map_err(|(err, recent)| format_streaming_err(&err, &recent))?;
    Ok(match target_gen {
        Some(g) => format!("Switched Nix profile to generation {}", g),
        None => "Rolled back Nix profile to previous generation".into(),
    })
}

pub fn profile_wipe_history(
    cfg: &AppConfig,
    profile_path: &Path,
    older_than: Option<&str>,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    validate_profile_target_path(profile_path)?;
    let dur_opt = match older_than.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let valid = raw
                .strip_suffix('d')
                .and_then(|n| n.parse::<u32>().ok())
                .is_some_and(|n| n >= 1);
            if !valid {
                return Err(
                    "Invalid duration: expected '<positive-integer>d' (e.g. 14d) or blank for all non-current generations."
                        .into(),
                );
            }
            Some(raw.to_string())
        }
        None => None,
    };

    if cfg.dry_run.value {
        let msg = match &dur_opt {
            Some(d) => format!("[Simulation Mode] Would wipe Nix profile history older than {}", d),
            None => "[Simulation Mode] Would wipe all non-current Nix profile generations".into(),
        };
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation".into(),
            detail: msg.clone(),
            log_line: Some(msg.clone()),
        });
        return Ok(msg);
    }

    let mut cmd = Command::new("nix");
    cmd.args([
        "--extra-experimental-features",
        "nix-command flakes",
        "profile",
        "wipe-history",
        "--profile",
    ])
    .arg(profile_path);
    if let Some(d) = &dur_opt {
        cmd.args(["--older-than", d]);
    }
    run_streaming_command(&mut cmd, "Wipe Profile History", 10, 100, on_progress)
        .map_err(|(err, recent)| format_streaming_err(&err, &recent))?;
    Ok("Pruned old Nix profile generations (current generation preserved).".into())
}

pub fn profile_diff_closures(profile_path: &Path) -> Result<String, String> {
    validate_profile_target_path(profile_path)?;
    let out = Command::new("nix")
        .args([
            "--extra-experimental-features",
            "nix-command flakes",
            "profile",
            "diff-closures",
            "--profile",
        ])
        .arg(profile_path)
        .output()
        .map_err(|e| format!("failed to execute nix profile diff-closures: {}", e))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "nix profile diff-closures failed".into()
        } else {
            stderr
        });
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(if text.is_empty() {
        "(No closure differences recorded across existing profile generations.)".into()
    } else {
        text
    })
}

pub fn inspect_store_dependencies(store_path: &str) -> Result<Vec<String>, String> {
    let trimmed = store_path.trim();
    if !trimmed.starts_with("/nix/store/") || !Path::new(trimmed).exists() {
        return Err("Store path must exist under /nix/store/.".into());
    }
    let out = Command::new("nix-store")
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

// ── Environment & Diagnostics ───────────────────────────────────────────────

pub fn read_nix_environment_info() -> NixEnvironmentInfo {
    let nix_version = Command::new("nix")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unavailable".into());

    let profiles_dir = resolve_profiles_dir();
    let active_link_path = resolve_active_profile_link();
    let active_link_target = active_link_path
        .as_ref()
        .and_then(|p| fs::read_link(p).ok())
        .map(|t| t.display().to_string());

    let daemon_socket_present = Path::new("/nix/var/nix/daemon-socket/socket").exists();
    let nix_conf = fs::read_to_string("/etc/nix/nix.conf").unwrap_or_default();
    let flakes_enabled = nix_conf.contains("flakes") || nix_version != "unavailable";

    NixEnvironmentInfo {
        nix_version,
        profiles_dir,
        active_link_path,
        active_link_target,
        daemon_socket_present,
        flakes_enabled,
    }
}

pub fn audit_nix_profiles_in(
    profiles_dir: &Path,
    active_link: Option<&Path>,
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
                    "{} is a broken symlink — switch active profile in Nix Profiles",
                    link.display()
                ),
            }),
            Err(_) => checks.push(CheckItem {
                category: "nix_profiles",
                name: "active_nix_profile_link".into(),
                status: "ok",
                detail: format!(
                    "No active {} symlink created yet (optional declarative-only system)",
                    link.display()
                ),
            }),
        }
    }

    let profiles = discover_nix_profiles_in(profiles_dir, active_link);
    let broken: Vec<String> = profiles
        .iter()
        .filter(|p| p.format == ProfileFormat::Broken)
        .map(|p| p.name.clone())
        .collect();
    if broken.is_empty() {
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
    } else {
        checks.push(CheckItem {
            category: "nix_profiles",
            name: "nix_profile_consistency".into(),
            status: "fail",
            detail: format!("Broken or corrupt Nix profile(s): {}", broken.join(", ")),
        });
    }

    checks
}

pub fn audit_nix_profiles() -> Vec<CheckItem> {
    let dir = resolve_profiles_dir();
    let link = resolve_active_profile_link();
    audit_nix_profiles_in(&dir, link.as_deref())
}

pub fn collect_nix_profiles_snapshot(selected_hint: Option<&str>) -> NixProfilesSnapshot {
    let env_info = read_nix_environment_info();
    let profiles = discover_nix_profiles_in(
        &env_info.profiles_dir,
        env_info.active_link_path.as_deref(),
    );
    let selected_name = selected_hint
        .and_then(|hint| profiles.iter().find(|p| p.name == hint).map(|p| p.name.clone()))
        .or_else(|| profiles.iter().find(|p| p.is_active).map(|p| p.name.clone()))
        .or_else(|| profiles.first().map(|p| p.name.clone()))
        .unwrap_or_default();

    let (packages, generations) = if let Some(sel) = profiles.iter().find(|p| p.name == selected_name) {
        (
            list_profile_packages(&sel.path).unwrap_or_default(),
            list_profile_generations(&sel.path),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let diagnostics = audit_nix_profiles_in(
        &env_info.profiles_dir,
        env_info.active_link_path.as_deref(),
    );

    NixProfilesSnapshot {
        env_info,
        profiles,
        selected_name,
        packages,
        generations,
        diagnostics,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileDiffItem {
    pub element_name: String,
    pub status: &'static str,
    pub left_detail: String,
    pub right_detail: String,
}

fn format_pkg_brief(p: &NixProfilePackage) -> String {
    let ver = if p.version.is_empty() { "—" } else { &p.version };
    if p.attr_path.is_empty() {
        ver.to_string()
    } else {
        format!("{} ({})", ver, p.attr_path)
    }
}

pub fn compare_nix_profiles(
    left_pkgs: &[NixProfilePackage],
    right_pkgs: &[NixProfilePackage],
) -> Vec<ProfileDiffItem> {
    let left_map: BTreeMap<&str, &NixProfilePackage> = left_pkgs
        .iter()
        .map(|p| (p.element_name.as_str(), p))
        .collect();
    let right_map: BTreeMap<&str, &NixProfilePackage> = right_pkgs
        .iter()
        .map(|p| (p.element_name.as_str(), p))
        .collect();

    let mut all_names: BTreeSet<&str> = BTreeSet::new();
    all_names.extend(left_map.keys().copied());
    all_names.extend(right_map.keys().copied());

    all_names
        .into_iter()
        .map(|name| match (left_map.get(name), right_map.get(name)) {
            (Some(l), None) => ProfileDiffItem {
                element_name: name.to_string(),
                status: "only_left",
                left_detail: format_pkg_brief(l),
                right_detail: "absent".into(),
            },
            (None, Some(r)) => ProfileDiffItem {
                element_name: name.to_string(),
                status: "only_right",
                left_detail: "absent".into(),
                right_detail: format_pkg_brief(r),
            },
            (Some(l), Some(r)) => {
                let same = l.version == r.version && l.store_paths == r.store_paths;
                ProfileDiffItem {
                    element_name: name.to_string(),
                    status: if same { "same" } else { "changed" },
                    left_detail: format_pkg_brief(l),
                    right_detail: format_pkg_brief(r),
                }
            }
            (None, None) => unreachable!(),
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileConflict {
    pub kind: &'static str,
    pub package: String,
    pub detail: String,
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

        if let Some(decl) = declared_manifest_pkgs.iter().find(|attr| {
            let attr_leaf = attr.rsplit('.').next().unwrap_or(attr);
            let p_leaf = p.attr_path.rsplit('.').next().unwrap_or("");
            p.element_name == **attr
                || p.element_name == attr_leaf
                || (!p_leaf.is_empty() && (p_leaf == attr_leaf || p.attr_path.ends_with(attr.as_str())))
        }) {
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
                    "Multiple elements in this Nix profile provide '{}' ({}); binary collisions or priority shadowing may occur.",
                    leaf,
                    elems.join(", ")
                ),
            });
        }
    }

    out
}

fn format_streaming_err(err: &str, recent: &[String]) -> String {
    if recent.is_empty() {
        err.to_string()
    } else {
        format!("{}\n{}", err, recent.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConfigOverrides;
    use std::collections::BTreeMap;

    #[test]
    fn test_profile_validators_and_version_extraction() {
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
        assert!(resolve_installable_spec("ripgrep;rm").is_err());
        assert!(resolve_installable_spec("--flag").is_err());
        assert!(resolve_installable_spec("foo bar").is_err());

        assert_eq!(
            extract_version_from_store_path("/nix/store/dairjlh6s3g7gjr3qy7sd7pfl5697kgs-antigravity-hub-2.35.2"),
            "2.35.2"
        );
        assert_eq!(
            extract_version_from_store_path("/nix/store/00000000000000000000000000000000-profile"),
            ""
        );
    }

    #[test]
    fn test_parse_v2_and_v3_profile_manifests() {
        let v3 = r#"{
          "elements": {
            "ripgrep": {
              "active": true,
              "attrPath": "legacyPackages.x86_64-linux.ripgrep",
              "originalUrl": "flake:nixpkgs",
              "priority": 5,
              "storePaths": ["/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-ripgrep-14.1.1"],
              "url": "github:NixOS/nixpkgs/abc"
            },
            "bat": {
              "active": true,
              "attrPath": "legacyPackages.x86_64-linux.bat",
              "originalUrl": "flake:nixpkgs",
              "priority": 5,
              "storePaths": ["/nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-bat-0.25.0"]
            }
          },
          "version": 3
        }"#;
        let (fmt3, pkgs3) = parse_profile_manifest_json(v3).unwrap();
        assert_eq!(fmt3, ProfileFormat::NixProfileV3);
        assert_eq!(pkgs3.len(), 2);
        assert_eq!(pkgs3[0].element_name, "bat");
        assert_eq!(pkgs3[0].version, "0.25.0");
        assert_eq!(pkgs3[1].element_name, "ripgrep");
        assert_eq!(pkgs3[1].version, "14.1.1");

        let v2 = r#"{
          "elements": [
            {
              "active": true,
              "attrPath": "packages.x86_64-linux.jq",
              "originalUrl": "flake:nixpkgs",
              "storePaths": ["/nix/store/cccccccccccccccccccccccccccccccc-jq-1.7.1"]
            }
          ],
          "version": 2
        }"#;
        let (fmt2, pkgs2) = parse_profile_manifest_json(v2).unwrap();
        assert_eq!(fmt2, ProfileFormat::NixProfileV2);
        assert_eq!(pkgs2[0].element_name, "jq");
        assert_eq!(pkgs2[0].version, "1.7.1");
    }

    #[test]
    fn test_discover_switch_delete_and_audit_profiles() {
        let dir = env::temp_dir().join(format!("strata-nixprof-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let profiles_dir = dir.join("profiles");
        let active_link = dir.join(".nix-profile");
        let gen1_store = dir.join("store/gen1");
        let dev1_store = dir.join("store/dev1");
        fs::create_dir_all(&profiles_dir).unwrap();
        fs::create_dir_all(&gen1_store).unwrap();
        fs::create_dir_all(&dev1_store).unwrap();

        fs::write(
            gen1_store.join("manifest.json"),
            r#"{"version":3,"elements":{"git":{"active":true,"attrPath":"legacyPackages.x86_64-linux.git","storePaths":["/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-git-2.47.0"]}}}"#,
        )
        .unwrap();
        fs::write(
            dev1_store.join("manifest.json"),
            r#"{"version":3,"elements":{}}"#,
        )
        .unwrap();

        symlink(&gen1_store, profiles_dir.join("profile-1-link")).unwrap();
        symlink("profile-1-link", profiles_dir.join("profile")).unwrap();
        symlink(&dev1_store, profiles_dir.join("dev-1-link")).unwrap();
        symlink("dev-1-link", profiles_dir.join("dev")).unwrap();
        symlink(profiles_dir.join("profile"), &active_link).unwrap();

        let listed = discover_nix_profiles_in(&profiles_dir, Some(&active_link));
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].name, "profile");
        assert!(listed[0].is_active);
        assert_eq!(listed[0].package_count, 1);
        assert_eq!(listed[0].generation_count, 1);
        assert_eq!(listed[1].name, "dev");
        assert!(!listed[1].is_active);
        assert_eq!(listed[1].format, ProfileFormat::Empty);

        let overrides = ConfigOverrides {
            flake_dir: Some(dir.clone()),
            manifest_path: Some(dir.join("manifest.json")),
            persist_root: Some(dir.join("persist")),
            lock_file: Some(dir.join("strata.lock")),
            ..Default::default()
        };
        let cfg = AppConfig::resolve_with_env(&overrides, &BTreeMap::new()).unwrap();

        // Active profile cannot be deleted
        assert!(delete_nix_profile_in(&cfg, &profiles_dir, Some(&active_link), "profile").is_err());

        // Switch active profile to 'dev', then delete 'profile'
        switch_active_nix_profile_in(&cfg, &profiles_dir, Some(&active_link), "dev").unwrap();
        let after_sw = discover_nix_profiles_in(&profiles_dir, Some(&active_link));
        assert_eq!(after_sw[0].name, "dev");
        assert!(after_sw[0].is_active);

        delete_nix_profile_in(&cfg, &profiles_dir, Some(&active_link), "profile").unwrap();
        let after_del = discover_nix_profiles_in(&profiles_dir, Some(&active_link));
        assert_eq!(after_del.len(), 1);
        assert!(!profiles_dir.join("profile-1-link").exists());

        // Audit catches broken symlink
        symlink("/nonexistent/store/broken", profiles_dir.join("broken")).unwrap();
        let checks = audit_nix_profiles_in(&profiles_dir, Some(&active_link));
        assert!(checks.iter().any(|c| c.name == "nix_profile_consistency" && c.status == "fail"));

        let left = vec![
            NixProfilePackage {
                element_name: "ripgrep".into(),
                attr_path: "legacyPackages.x86_64-linux.ripgrep".into(),
                original_url: String::new(),
                url: String::new(),
                store_paths: vec!["/nix/store/111-ripgrep-14.0".into()],
                version: "14.0".into(),
                priority: 5,
                active: true,
            },
            NixProfilePackage {
                element_name: "git".into(),
                attr_path: "legacyPackages.x86_64-linux.git".into(),
                original_url: String::new(),
                url: String::new(),
                store_paths: vec!["/nix/store/222-git-2.46".into()],
                version: "2.46".into(),
                priority: 5,
                active: true,
            },
        ];
        let right = vec![
            NixProfilePackage {
                element_name: "ripgrep".into(),
                attr_path: "legacyPackages.x86_64-linux.ripgrep".into(),
                original_url: String::new(),
                url: String::new(),
                store_paths: vec!["/nix/store/333-ripgrep-14.1".into()],
                version: "14.1".into(),
                priority: 5,
                active: true,
            },
            NixProfilePackage {
                element_name: "fd".into(),
                attr_path: "legacyPackages.x86_64-linux.fd".into(),
                original_url: String::new(),
                url: String::new(),
                store_paths: vec!["/nix/store/444-fd-10.0".into()],
                version: "10.0".into(),
                priority: 5,
                active: true,
            },
        ];
        let diff = compare_nix_profiles(&left, &right);
        assert_eq!(diff.len(), 3);
        assert_eq!(diff[0].element_name, "fd");
        assert_eq!(diff[0].status, "only_right");
        assert_eq!(diff[1].element_name, "git");
        assert_eq!(diff[1].status, "only_left");
        assert_eq!(diff[2].element_name, "ripgrep");
        assert_eq!(diff[2].status, "changed");

        let conflicts = detect_profile_package_conflicts(
            &[
                left[0].clone(),
                NixProfilePackage {
                    element_name: "ripgrep-1".into(),
                    attr_path: "legacyPackages.x86_64-linux.ripgrep".into(),
                    original_url: String::new(),
                    url: String::new(),
                    store_paths: vec![],
                    version: "14.0".into(),
                    priority: 5,
                    active: true,
                },
            ],
            &["ripgrep".into()],
        );
        assert!(conflicts.iter().any(|c| c.kind == "manifest_overlap"));
        assert!(conflicts.iter().any(|c| c.kind == "duplicate_profile_entry"));

        let _ = fs::remove_dir_all(&dir);
    }
}
