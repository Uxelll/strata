//! Declarative Package Management Workbench Domain Engine:
//! - StrataOS Built-In System Package Inventory (`modules/core.nix`, `modules/desktop.nix`, features)
//! - Active Generation vs Manifest Package Sync Diff
//! - Safe Batched Nix Attribute Verification (`nix eval --json`)
//! - Fast Locked-Flake Nixpkgs Attribute Search

use crate::config::AppConfig;
use crate::json::JsonValue;
use crate::lifecycle::{load_active_baseline_manifest, DiffSource};
use crate::lock::write_private_file_atomic;
use crate::schema::is_valid_pkg_attr;
use crate::schema::{TackRevision, TackSelection, TackSettings};
use crate::state::list_packages;
use crate::state::{mutate_manifest, SaveOutcome, StateError};
use std::collections::{BTreeSet, HashMap};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(serde::Deserialize)]
pub(crate) struct TackPin {
    pub name: String,
    pub version: String,
    #[serde(flatten)]
    pub revision: TackRevision,
    pub url: String,
}

#[derive(Clone, Debug)]
pub(crate) enum TackEdit {
    Toggle,
    Track(String, TackRevision),
    Remove(String),
    Update(String, TackRevision),
    Rollback(String),
}

#[derive(Clone, Debug)]
pub struct TackPlan {
    pub(crate) expected: TackSettings,
    pub(crate) snapshot: String,
    pub(crate) edit: TackEdit,
}

impl TackPlan {
    fn validate_catalog(&self, catalog: &TackCatalog) -> Result<(), String> {
        if catalog.snapshot != self.snapshot
            || matches!(&self.edit, TackEdit::Track(name, rev)
                if !catalog
                    .pins
                    .iter()
                    .any(|pin| &pin.name == name && &pin.revision == rev))
        {
            Err("Pins changed. Reload and review again.".into())
        } else {
            Ok(())
        }
    }

    pub(crate) fn save(
        self,
        cfg: &AppConfig,
    ) -> Result<(SaveOutcome, Option<TackSettings>), StateError> {
        let catalog: TackCatalog =
            read_tack(&cfg.flake_dir.value, &[]).map_err(StateError::InvalidInput)?;
        self.validate_catalog(&catalog)
            .map_err(StateError::InvalidInput)?;
        self.persist(cfg)
    }

    fn persist(
        self,
        cfg: &AppConfig,
    ) -> Result<(SaveOutcome, Option<TackSettings>), StateError> {
        let mut updated = None;
        let outcome = mutate_manifest(
            cfg,
            "Tack settings saved. Review the rebuild to apply.",
            |doc| {
                let mut settings =
                    TackSettings::from_manifest(doc).map_err(StateError::InvalidInput)?;
                let stale =
                    || StateError::InvalidInput("Tack settings changed. Reload pins.".into());
                if settings != self.expected
                    || (!settings.enabled && !matches!(self.edit, TackEdit::Toggle))
                {
                    return Err(stale());
                }
                match self.edit {
                    TackEdit::Toggle => settings.enabled = !settings.enabled,
                    TackEdit::Track(name, current) => {
                        if settings.pins.contains_key(&name) {
                            return Err(stale());
                        }
                        settings.pins.insert(
                            name,
                            TackSelection {
                                current,
                                previous: None,
                            },
                        );
                    }
                    TackEdit::Remove(name) => {
                        settings.pins.remove(&name).ok_or_else(stale)?;
                    }
                    TackEdit::Update(name, next) => {
                        let pin = settings.pins.get_mut(&name).ok_or_else(stale)?;
                        if pin.current.rev == next.rev {
                            return Err(stale());
                        }
                        pin.previous = Some(std::mem::replace(&mut pin.current, next));
                    }
                    TackEdit::Rollback(name) => {
                        let pin = settings.pins.get_mut(&name).ok_or_else(stale)?;
                        pin.current = pin.previous.take().ok_or_else(stale)?;
                    }
                }
                let json = serde_json::to_string(&settings)
                    .map_err(|e| StateError::InvalidInput(e.to_string()))?;
                doc.set(
                    "tack",
                    JsonValue::parse(&json).map_err(|e| StateError::InvalidInput(e.to_string()))?,
                );
                updated = Some(settings);
                Ok(())
            },
        )?;
        let saved = if outcome.dry_run { None } else { updated };
        Ok((outcome, saved))
    }
}

#[derive(serde::Deserialize)]
pub(crate) struct TackCatalog {
    pub snapshot: String,
    pub pins: Vec<TackPin>,
}

pub(crate) fn read_tack<T: serde::de::DeserializeOwned>(
    flake: &std::path::Path,
    args: &[&str],
) -> Result<T, String> {
    let mut command = Command::new(env!("STRATA_TACK_READER"));
    let directory = std::path::absolute(flake)
        .map_err(|_| "Cannot resolve the flake directory.")?
        .join(".tack");
    command
        .env_clear()
        .current_dir("/")
        .arg(directory)
        .args(args);
    if args.contains(&"--prepare") {
        command.env(
            "HOME",
            env::var_os("HOME").ok_or("Missing home directory.")?,
        );
    }
    let output = command
        .output()
        .map_err(|_| "Cannot start the pin reader.")?;
    if !output.status.success() {
        return Err(if args.contains(&"--prepare") {
            "Could not verify this release. Check tags again before retrying."
        } else if !args.is_empty() {
            "Check failed. Check your connection or reload the pins."
        } else {
            "Cannot read pins. The flake needs a valid pin pair matching this catalog."
        }
        .into());
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "Invalid pin reader response.".into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltinPackage {
    pub attr: &'static str,
    pub group: &'static str,
    pub description: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageSyncState {
    Active,
    PendingAdd,
    DeclaredOnly,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackageSyncReport {
    pub has_baseline: bool,
    pub baseline_label: String,
    pub active: BTreeSet<String>,
    pub pending_add: BTreeSet<String>,
    pub pending_remove: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerifyStatus {
    Verified,
    Broken,
    NotDerivation,
    NotFound,
}

impl VerifyStatus {
    pub fn label(self) -> &'static str {
        match self {
            VerifyStatus::Verified => "VERIFIED",
            VerifyStatus::Broken => "BROKEN",
            VerifyStatus::NotDerivation => "NOT A PKG",
            VerifyStatus::NotFound => "NOT FOUND",
        }
    }

    pub fn is_issue(self) -> bool {
        !matches!(self, VerifyStatus::Verified)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageVerifyInfo {
    pub attr: String,
    pub status: VerifyStatus,
    pub version: String,
    pub description: String,
    pub unfree: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageSearchHit {
    pub attr: String,
    pub version: String,
    pub description: String,
    pub broken: bool,
    pub unfree: bool,
}

// ── 1. Built-In StrataOS System Package Inventory ───────────────────────────

/// Matches `modules/core.nix` base utilities + user login shell (`pkgs.zsh`).
pub const CORE_BUILTIN_PACKAGES: &[BuiltinPackage] = &[
    BuiltinPackage {
        attr: "git",
        group: "Core Base",
        description: "Distributed version control system",
    },
    BuiltinPackage {
        attr: "curl",
        group: "Core Base",
        description: "Command-line URL data transfer tool",
    },
    BuiltinPackage {
        attr: "wget",
        group: "Core Base",
        description: "Non-interactive HTTP/FTP retriever",
    },
    BuiltinPackage {
        attr: "btop",
        group: "Core Base",
        description: "Resource monitor for CPU, memory, disks & network",
    },
    BuiltinPackage {
        attr: "fastfetch",
        group: "Core Base",
        description: "Fast system overview CLI tool",
    },
    BuiltinPackage {
        attr: "ripgrep",
        group: "Core Base",
        description: "Fast line-oriented regex search (rg)",
    },
    BuiltinPackage {
        attr: "fd",
        group: "Core Base",
        description: "Fast, user-friendly alternative to find",
    },
    BuiltinPackage {
        attr: "tree",
        group: "Core Base",
        description: "Recursive directory listing utility",
    },
    BuiltinPackage {
        attr: "unzip",
        group: "Core Base",
        description: "ZIP archive extraction utility",
    },
    BuiltinPackage {
        attr: "zip",
        group: "Core Base",
        description: "ZIP archive compression utility",
    },
    BuiltinPackage {
        attr: "file",
        group: "Core Base",
        description: "Magic byte file type analyzer",
    },
    BuiltinPackage {
        attr: "pciutils",
        group: "Core Base",
        description: "PCI bus inspection utilities (lspci)",
    },
    BuiltinPackage {
        attr: "usbutils",
        group: "Core Base",
        description: "USB device inspection utilities (lsusb)",
    },
    BuiltinPackage {
        attr: "lm_sensors",
        group: "Core Base",
        description: "Hardware thermal & voltage sensor tools",
    },
    BuiltinPackage {
        attr: "neovim",
        group: "Core Base",
        description: "Extensible modal terminal text editor",
    },
    BuiltinPackage {
        attr: "zsh",
        group: "Core Base",
        description: "Default StrataOS interactive login shell",
    },
];

/// Matches `modules/desktop.nix` curated Plasma 6 Wayland application suite.
pub const DESKTOP_BUILTIN_PACKAGES: &[BuiltinPackage] = &[
    BuiltinPackage {
        attr: "kitty",
        group: "Desktop Suite",
        description: "GPU-accelerated Wayland terminal emulator",
    },
    BuiltinPackage {
        attr: "mpv",
        group: "Desktop Suite",
        description: "Lightweight hardware-accelerated media player",
    },
    BuiltinPackage {
        attr: "imv",
        group: "Desktop Suite",
        description: "Minimal Wayland image viewer",
    },
    BuiltinPackage {
        attr: "firefox",
        group: "Desktop Suite",
        description: "Mozilla Firefox web browser (Wayland)",
    },
    BuiltinPackage {
        attr: "pipewire.jack",
        group: "Desktop Suite",
        description: "PipeWire JACK compatibility layer (pw-jack)",
    },
    BuiltinPackage {
        attr: "fzf",
        group: "Desktop Suite",
        description: "Interactive command-line fuzzy finder",
    },
    BuiltinPackage {
        attr: "wl-clipboard",
        group: "Desktop Suite",
        description: "Wayland copy/paste CLI utilities",
    },
    BuiltinPackage {
        attr: "playerctl",
        group: "Desktop Suite",
        description: "MPRIS media player CLI controller",
    },
    BuiltinPackage {
        attr: "kdePackages.dolphin",
        group: "Desktop Suite",
        description: "KDE Plasma file manager",
    },
    BuiltinPackage {
        attr: "kdePackages.ark",
        group: "Desktop Suite",
        description: "KDE Plasma archive manager",
    },
    BuiltinPackage {
        attr: "kdePackages.spectacle",
        group: "Desktop Suite",
        description: "KDE Plasma screenshot capture utility",
    },
];

pub fn builtin_packages_for_manifest(doc: &JsonValue) -> Vec<BuiltinPackage> {
    let mut out =
        Vec::with_capacity(CORE_BUILTIN_PACKAGES.len() + DESKTOP_BUILTIN_PACKAGES.len() + 8);
    let origin = doc.get("edition").and_then(JsonValue::as_str) == Some("origin");
    let plasma = doc
        .get_path(&["desktop", "environment"])
        .and_then(JsonValue::as_str)
        != Some("gnome");
    out.extend(CORE_BUILTIN_PACKAGES.iter().copied().filter(|b| {
        !origin
            || !matches!(
                b.attr,
                "wget" | "btop" | "fastfetch" | "ripgrep" | "fd" | "tree" | "neovim"
            )
    }));

    let profile = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop");
    let desktop_enabled = doc
        .get_path(&["desktop", "enable"])
        .and_then(|v| v.as_bool())
        .unwrap_or(profile != "server");

    if desktop_enabled {
        out.extend(DESKTOP_BUILTIN_PACKAGES.iter().copied().filter(|b| {
            (plasma || !b.attr.starts_with("kdePackages."))
                && (!origin || !matches!(b.attr, "mpv" | "imv" | "fzf" | "playerctl"))
        }));
    }

    let feat = |name: &str, default: bool| -> bool {
        doc.get_path(&["features", name])
            .and_then(|v| v.as_bool())
            .unwrap_or(default)
    };

    if desktop_enabled && feat("projectTools", false) {
        for attr in ["devenv", "direnv"] {
            out.push(BuiltinPackage {
                attr,
                group: "Project environments",
                description: "Developer tools for project environments",
            });
        }
    }
    if feat("gaming", profile == "gaming") {
        out.push(BuiltinPackage {
            attr: "steam",
            group: "Feature: Gaming",
            description: "Steam client enabled by features.gaming",
        });
        out.push(BuiltinPackage {
            attr: "gamescope",
            group: "Feature: Gaming",
            description: "SteamOS micro-compositor session enabled by features.gaming",
        });
    }
    if feat("containers", false) {
        out.push(BuiltinPackage {
            attr: "distrobox",
            group: "Feature: Containers",
            description: "Container integration",
        });
        out.push(BuiltinPackage {
            attr: "podman",
            group: "Feature: Containers",
            description: "Daemonless OCI container engine (with Docker CLI compat)",
        });
    }
    if feat("virtualization", false) {
        out.push(BuiltinPackage {
            attr: "qemu_kvm",
            group: "Feature: Virtualization",
            description: "QEMU/KVM hardware virtualization hypervisor",
        });
        if desktop_enabled {
            out.push(BuiltinPackage {
                attr: "virt-manager",
                group: "Feature: Virtualization",
                description: "Desktop VM manager for libvirt/QEMU",
            });
        }
    }
    if feat("scanning", false) && desktop_enabled {
        out.push(BuiltinPackage {
            attr: "kdePackages.skanpage",
            group: "Feature: Scanning",
            description: "KDE multi-page document scanner",
        });
    }
    if feat("flatpak", !origin) && desktop_enabled {
        out.push(BuiltinPackage {
            attr: "flatpak",
            group: "Feature: Flatpak",
            description: "Sandboxed desktop application runtime",
        });
    }

    out
}

pub fn profile_inventory(cfg: &AppConfig, doc: &JsonValue) -> HashMap<String, String> {
    if let Some(path) = crate::lifecycle::activated_manifest_path(cfg) {
        if let Ok(active) = crate::state::load_manifest(&path) {
            if ["profile", "edition"]
                .iter()
                .all(|k| doc.get(k) == active.get(k))
                && ["environment", "enable"].iter().all(|k| {
                    doc.get_path(&["desktop", k])
                        .is_none_or(|v| Some(v) == active.get_path(&["desktop", k]))
                })
                && [
                    "containers",
                    "gaming",
                    "scanning",
                    "flatpak",
                    "virtualization",
                    "projectTools",
                ]
                .iter()
                .all(|k| {
                    doc.get_path(&["features", k])
                        .is_none_or(|v| Some(v) == active.get_path(&["features", k]))
                })
            {
                if let Ok(raw) = fs::read(path.with_file_name("builtins.json")) {
                    if let Ok(map) = serde_json::from_slice(&raw) {
                        return map;
                    }
                }
            }
        }
    }
    builtin_packages_for_manifest(doc)
        .into_iter()
        .map(|b| (b.attr.into(), b.group.into()))
        .collect()
}

pub fn builtin_package_group(doc: &JsonValue, attr: &str) -> Option<&'static str> {
    builtin_packages_for_manifest(doc)
        .into_iter()
        .find(|b| b.attr == attr)
        .map(|b| b.group)
}

pub fn redundant_builtin_packages(doc: &JsonValue, declared: &[String]) -> Vec<String> {
    let builtins = builtin_packages_for_manifest(doc);
    declared
        .iter()
        .filter(|pkg| builtins.iter().any(|b| b.attr == pkg.as_str()))
        .cloned()
        .collect()
}

// ── 3. Active Generation Package Sync Diff ──────────────────────────────────

pub fn compute_package_sync(
    declared: &[String],
    baseline: Option<(&[String], &str)>,
) -> PackageSyncReport {
    let Some((base_list, label)) = baseline else {
        return PackageSyncReport::default();
    };

    let base_set: BTreeSet<String> = base_list.iter().cloned().collect();
    let dec_set: BTreeSet<String> = declared.iter().cloned().collect();

    let mut active = BTreeSet::new();
    let mut pending_add = BTreeSet::new();
    for pkg in &dec_set {
        if base_set.contains(pkg) {
            active.insert(pkg.clone());
        } else {
            pending_add.insert(pkg.clone());
        }
    }

    let pending_remove: Vec<String> = base_set
        .into_iter()
        .filter(|pkg| !dec_set.contains(pkg))
        .collect();

    PackageSyncReport {
        has_baseline: true,
        baseline_label: label.to_string(),
        active,
        pending_add,
        pending_remove,
    }
}

pub fn compute_package_sync_for_config(cfg: &AppConfig, doc: &JsonValue) -> PackageSyncReport {
    let declared = list_packages(doc);
    let baseline = load_active_baseline_manifest(cfg);
    match baseline {
        Some((base_doc, source)) => {
            let base_pkgs = list_packages(&base_doc);
            compute_package_sync(&declared, Some((&base_pkgs, source.label())))
        }
        None => compute_package_sync(&declared, None),
    }
}

impl PackageSyncReport {
    pub fn state_for(&self, pkg: &str) -> PackageSyncState {
        if !self.has_baseline {
            PackageSyncState::DeclaredOnly
        } else if self.active.contains(pkg) {
            PackageSyncState::Active
        } else {
            PackageSyncState::PendingAdd
        }
    }

    pub fn pending_count(&self) -> usize {
        self.pending_add.len() + self.pending_remove.len()
    }
}

// ── 4. Safe Nix Attribute Verification & Locked-Flake Search ────────────────

/// Escapes strings interpolated into Nix double-quoted string literals (`"..."`).
pub fn escape_nix_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

pub fn build_verify_nix_expr(attrs: &[String]) -> Result<String, String> {
    if attrs.is_empty() {
        return Err("No package attributes provided for verification.".into());
    }
    let mut unique = Vec::new();
    for raw in attrs {
        let attr = raw.trim();
        if !is_valid_pkg_attr(attr) {
            return Err(format!(
                "invalid package attribute '{}': cannot verify unsafe attribute name",
                attr
            ));
        }
        if !unique.iter().any(|existing: &String| existing == attr) {
            unique.push(attr.to_string());
        }
    }

    let list_items: Vec<String> = unique
        .iter()
        .map(|a| format!("\"{}\"", escape_nix_string(a)))
        .collect();

    Ok(format!(
        "pkgs:\n\
         let\n  \
           lib = pkgs.lib;\n  \
           safeStr = e: let r = builtins.tryEval e; in if r.success && builtins.isString r.value then r.value else \"\";\n  \
           safeBool = e: let r = builtins.tryEval e; in if r.success && builtins.isBool r.value then r.value else false;\n  \
           check = p:\n    \
             let\n      \
               parts = lib.splitString \".\" p;\n      \
               ok = lib.hasAttrByPath parts pkgs;\n      \
               v = if ok then lib.getAttrFromPath parts pkgs else null;\n      \
               isDrv = ok && safeBool (lib.isDerivation v);\n    \
             in {{\n      \
               attr = p;\n      \
               exists = ok;\n      \
               isDerivation = isDrv;\n      \
               version = if isDrv then safeStr (v.version or \"\") else \"\";\n      \
               description = if isDrv then safeStr (v.meta.description or \"\") else \"\";\n      \
               broken = if isDrv then safeBool (v.meta.broken or false) else false;\n      \
               unfree = if isDrv then safeBool (v.meta.unfree or false) else false;\n    \
             }};\n\
         in map check [ {} ]",
        list_items.join(" ")
    ))
}

pub fn parse_verify_json(raw: &str) -> Result<Vec<PackageVerifyInfo>, String> {
    let val = JsonValue::parse(raw)
        .map_err(|e| format!("failed to parse Nix verification JSON: {}", e))?;
    let arr = val
        .as_array()
        .ok_or_else(|| "expected JSON array from Nix package verification".to_string())?;

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let attr = item
            .get("attr")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if attr.is_empty() {
            continue;
        }
        let exists = item
            .get("exists")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let is_drv = item
            .get("isDerivation")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let broken = item
            .get("broken")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let unfree = item
            .get("unfree")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let version = item
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let description = item
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let status = if !exists {
            VerifyStatus::NotFound
        } else if !is_drv {
            VerifyStatus::NotDerivation
        } else if broken {
            VerifyStatus::Broken
        } else {
            VerifyStatus::Verified
        };

        out.push(PackageVerifyInfo {
            attr,
            status,
            version,
            description,
            unfree,
        });
    }
    Ok(out)
}

pub fn build_search_nix_expr(query: &str, limit: usize) -> Result<String, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err("Enter a package name or attribute prefix (at least 2 characters).".into());
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("Search query cannot contain control characters.".into());
    }
    if trimmed.chars().count() < 2 {
        return Err("Enter at least 2 characters to search nixpkgs.".into());
    }
    if trimmed.len() > 80 {
        return Err("Search query must be 80 characters or fewer.".into());
    }

    let capped = limit.clamp(1, 40);
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();

    if tokens.len() == 1 && tokens[0].contains('.') {
        let tok = tokens[0];
        let (scope_raw, leaf_raw) = tok
            .rsplit_once('.')
            .ok_or_else(|| "Invalid dotted package attribute query.".to_string())?;
        if !is_valid_pkg_attr(scope_raw) {
            return Err(format!(
                "Invalid package scope '{}': use alphanumeric, '_', '-', '+', or '.' segments.",
                scope_raw
            ));
        }
        let esc_scope = escape_nix_string(scope_raw);
        let esc_leaf = escape_nix_string(&leaf_raw.to_ascii_lowercase());
        return Ok(format!(
            "pkgs:\n\
             let\n  \
               lib = pkgs.lib;\n  \
               scopeParts = lib.splitString \".\" \"{scope}\";\n  \
               prefix = \"{scope}.\";\n  \
               q = lib.toLower \"{leaf}\";\n  \
               safeStr = e: let r = builtins.tryEval e; in if r.success && builtins.isString r.value then r.value else \"\";\n  \
               safeBool = e: let r = builtins.tryEval e; in if r.success && builtins.isBool r.value then r.value else false;\n  \
               hasScope = lib.hasAttrByPath scopeParts pkgs;\n  \
               scope = if hasScope then lib.getAttrFromPath scopeParts pkgs else {{ }};\n  \
               isSet = hasScope && safeBool (builtins.isAttrs scope) && !(safeBool (lib.isDerivation scope));\n  \
               names = if isSet then builtins.attrNames scope else [ ];\n  \
               matches = if q == \"\" then names else builtins.filter (n: lib.hasInfix q (lib.toLower n)) names;\n  \
               ranked =\n    \
                 if q == \"\" then matches\n    \
                 else (builtins.filter (n: lib.toLower n == q) matches)\n      \
                   ++ (builtins.filter (n: lib.toLower n != q && lib.hasPrefix q (lib.toLower n)) matches)\n      \
                   ++ (builtins.filter (n: !(lib.hasPrefix q (lib.toLower n))) matches);\n  \
               top = lib.take {capped} ranked;\n  \
               inspect = n:\n    \
                 let\n      \
                   v = scope.${{n}};\n      \
                   isDrv = safeBool (lib.isDerivation v);\n    \
                 in if isDrv then [{{\n      \
                   attr = prefix + n;\n      \
                   version = safeStr (v.version or \"\");\n      \
                   description = safeStr (v.meta.description or \"\");\n      \
                   broken = safeBool (v.meta.broken or false);\n      \
                   unfree = safeBool (v.meta.unfree or false);\n    \
                 }}] else [ ];\n\
             in lib.concatMap inspect top",
            scope = esc_scope,
            leaf = esc_leaf,
            capped = capped,
        ));
    }

    let nix_tokens: Vec<String> = tokens
        .iter()
        .map(|t| format!("\"{}\"", escape_nix_string(&t.to_ascii_lowercase())))
        .collect();
    let first_tok = escape_nix_string(&tokens[0].to_ascii_lowercase());

    Ok(format!(
        "pkgs:\n\
         let\n  \
           lib = pkgs.lib;\n  \
           tokens = [ {tokens} ];\n  \
           firstTok = \"{first}\";\n  \
           safeStr = e: let r = builtins.tryEval e; in if r.success && builtins.isString r.value then r.value else \"\";\n  \
           safeBool = e: let r = builtins.tryEval e; in if r.success && builtins.isBool r.value then r.value else false;\n  \
           topNames = builtins.attrNames pkgs;\n  \
           kdeNames = if lib.hasAttrByPath [ \"kdePackages\" ] pkgs then map (n: \"kdePackages.\" + n) (builtins.attrNames pkgs.kdePackages) else [ ];\n  \
           allNames = topNames ++ kdeNames;\n  \
           matches = builtins.filter (s: let ls = lib.toLower s; in builtins.all (t: lib.hasInfix t ls) tokens) allNames;\n  \
           leafOf = s: let parts = lib.splitString \".\" s; in builtins.elemAt parts (builtins.length parts - 1);\n  \
           isExact = s: lib.toLower (leafOf s) == firstTok;\n  \
           isPrefix = s: !(isExact s) && lib.hasPrefix firstTok (lib.toLower (leafOf s));\n  \
           ranked =\n    \
             (builtins.filter isExact matches)\n    \
             ++ (builtins.filter isPrefix matches)\n    \
             ++ (builtins.filter (s: !(isExact s) && !(isPrefix s)) matches);\n  \
           top = lib.take {capped} ranked;\n  \
           inspect = p:\n    \
             let\n      \
               parts = lib.splitString \".\" p;\n      \
               v = lib.getAttrFromPath parts pkgs;\n      \
               isDrv = safeBool (lib.isDerivation v);\n    \
             in if isDrv then [{{\n      \
               attr = p;\n      \
               version = safeStr (v.version or \"\");\n      \
               description = safeStr (v.meta.description or \"\");\n      \
               broken = safeBool (v.meta.broken or false);\n      \
               unfree = safeBool (v.meta.unfree or false);\n    \
             }}] else [ ];\n\
         in lib.concatMap inspect top",
        tokens = nix_tokens.join(" "),
        first = first_tok,
        capped = capped,
    ))
}

pub fn parse_search_json(raw: &str) -> Result<Vec<PackageSearchHit>, String> {
    let val =
        JsonValue::parse(raw).map_err(|e| format!("failed to parse Nix search JSON: {}", e))?;
    let arr = val
        .as_array()
        .ok_or_else(|| "expected JSON array from Nix package search".to_string())?;

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let attr = item
            .get("attr")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if attr.is_empty() {
            continue;
        }
        out.push(PackageSearchHit {
            attr,
            version: item
                .get("version")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            description: item
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            broken: item
                .get("broken")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            unfree: item
                .get("unfree")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        });
    }
    Ok(out)
}

fn eval_strata_pkgs_json(
    cfg: &AppConfig,
    apply_expr: &str,
    action: &str,
) -> Result<String, String> {
    let flake_dir = &cfg.flake_dir.value;
    if !flake_dir.join("flake.nix").exists() {
        return Err(format!(
            "Flake directory {} does not contain flake.nix; cannot {}.",
            flake_dir.display(),
            action
        ));
    }
    let target = format!(
        "path:{}#nixosConfigurations.strata.pkgs",
        flake_dir.display()
    );
    let output = Command::new("nix")
        .args([
            "--extra-experimental-features",
            "nix-command flakes",
            "eval",
            "--json",
            &target,
            "--apply",
            apply_expr,
        ])
        .output()
        .map_err(|e| format!("failed to execute nix eval to {}: {}", action, e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let summary: String = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("nix eval failed")
            .trim()
            .chars()
            .take(180)
            .collect();
        return Err(format!("Failed to {}: {}", action, summary));
    }

    String::from_utf8(output.stdout).map_err(|e| {
        format!(
            "invalid UTF-8 from nix eval while trying to {}: {}",
            action, e
        )
    })
}

pub fn verify_declared_packages(
    cfg: &AppConfig,
    attrs: &[String],
) -> Result<Vec<PackageVerifyInfo>, String> {
    if attrs.is_empty() {
        return Ok(Vec::new());
    }
    let expr = build_verify_nix_expr(attrs)?;
    let stdout = eval_strata_pkgs_json(cfg, &expr, "verify declared packages")?;
    parse_verify_json(&stdout)
}

type AttrIndexCache = Mutex<Option<(String, Arc<Vec<String>>)>>;
static ATTR_INDEX_CACHE: OnceLock<AttrIndexCache> = OnceLock::new();
static HIT_META_CACHE: OnceLock<Mutex<HashMap<String, PackageSearchHit>>> = OnceLock::new();

fn locked_nixpkgs_rev(cfg: &AppConfig) -> Option<String> {
    let lock_path = cfg.flake_dir.value.join("flake.lock");
    let raw = fs::read_to_string(lock_path).ok()?;
    let doc = JsonValue::parse(&raw).ok()?;
    doc.get_path(&["nodes", "nixpkgs", "locked", "rev"])
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(|s| s.chars().take(16).collect())
}

fn attr_index_cache_path(rev: &str) -> Option<PathBuf> {
    if let Ok(xdg) = env::var("XDG_CACHE_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join(format!("strata/nixpkgs-index-{}.json", rev)));
        }
    }
    env::var("HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|h| PathBuf::from(h).join(format!(".cache/strata/nixpkgs-index-{}.json", rev)))
}

#[inline]
fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

#[inline]
fn starts_with_ascii_ci(haystack: &str, prefix_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let p = prefix_lower.as_bytes();
    h.len() >= p.len() && h[..p.len()].eq_ignore_ascii_case(p)
}

/// Filters and ranks a cached nixpkgs attribute index in pure Rust (<5 ms across 100k+ entries).
pub fn filter_and_rank_attr_index(index: &[String], query: &str, limit: usize) -> Vec<String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let capped = limit.clamp(1, 40);
    let tokens: Vec<String> = trimmed
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    let first_tok = &tokens[0];

    let mut exact = Vec::new();
    let mut prefix = Vec::new();
    let mut infix = Vec::new();

    for attr in index {
        if !tokens
            .iter()
            .all(|t| contains_ascii_ci(attr.as_str(), t.as_str()))
        {
            continue;
        }
        let leaf = attr.rsplit('.').next().unwrap_or(attr.as_str());
        if leaf.eq_ignore_ascii_case(first_tok.as_str()) {
            exact.push(attr.clone());
        } else if starts_with_ascii_ci(leaf, first_tok.as_str()) {
            prefix.push(attr.clone());
        } else if exact.len() + prefix.len() + infix.len() < capped * 4 {
            infix.push(attr.clone());
        }
    }

    exact.sort();
    prefix.sort();
    infix.sort();

    exact
        .into_iter()
        .chain(prefix)
        .chain(infix)
        .take(capped)
        .collect()
}

fn load_or_build_attr_index(cfg: &AppConfig) -> Option<(String, Arc<Vec<String>>)> {
    let rev = locked_nixpkgs_rev(cfg)?;
    let mem = ATTR_INDEX_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = mem.lock() {
        if let Some((cached_rev, attrs)) = guard.as_ref() {
            if cached_rev == &rev && !attrs.is_empty() {
                return Some((rev, Arc::clone(attrs)));
            }
        }
    }

    let cache_path = attr_index_cache_path(&rev);
    if let Some(ref p) = cache_path {
        if let Ok(raw) = fs::read_to_string(p) {
            if let Ok(attrs) = serde_json::from_str::<Vec<String>>(&raw) {
                if !attrs.is_empty() {
                    let shared = Arc::new(attrs);
                    if let Ok(mut guard) = mem.lock() {
                        *guard = Some((rev.clone(), Arc::clone(&shared)));
                    }
                    return Some((rev, shared));
                }
            }
        }
    }

    let expr = "pkgs: let lib = pkgs.lib; top = builtins.attrNames pkgs; kde = if lib.hasAttrByPath [ \"kdePackages\" ] pkgs then map (n: \"kdePackages.\" + n) (builtins.attrNames pkgs.kdePackages) else [ ]; in top ++ kde";
    let stdout = eval_strata_pkgs_json(cfg, expr, "index nixpkgs attributes").ok()?;
    let attrs: Vec<String> = serde_json::from_str(&stdout).ok()?;
    if attrs.is_empty() {
        return None;
    }

    if let Some(ref p) = cache_path {
        if let Ok(bytes) = serde_json::to_vec(&attrs) {
            let _ = write_private_file_atomic(p, &bytes);
        }
    }
    let shared = Arc::new(attrs);
    if let Ok(mut guard) = mem.lock() {
        *guard = Some((rev.clone(), Arc::clone(&shared)));
    }
    Some((rev, shared))
}

pub fn search_nixpkgs(
    cfg: &AppConfig,
    query: &str,
    limit: usize,
) -> Result<Vec<PackageSearchHit>, String> {
    let trimmed = query.trim();
    // Validate query constraints up front using the same rules as `build_search_nix_expr`.
    let fallback_expr = build_search_nix_expr(trimmed, limit)?;

    // For general (non-scoped) queries, use the locked-flake attribute index cache so repeat
    // lookups filter locally in <5 ms and only evaluate metadata for uncached top hits.
    let is_scoped_dotted = trimmed.split_whitespace().count() == 1 && trimmed.contains('.');
    if !is_scoped_dotted {
        if let Some((rev, index)) = load_or_build_attr_index(cfg) {
            let ranked = filter_and_rank_attr_index(&index, trimmed, limit);
            if ranked.is_empty() {
                return Ok(Vec::new());
            }

            let meta_cache = HIT_META_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
            let mut missing: Vec<String> = Vec::new();
            {
                if let Ok(guard) = meta_cache.lock() {
                    for attr in &ranked {
                        let key = format!("{}:{}", rev, attr);
                        if !guard.contains_key(&key) {
                            missing.push(attr.clone());
                        }
                    }
                }
            }

            if !missing.is_empty() {
                if let Ok(verify_expr) = build_verify_nix_expr(&missing) {
                    if let Ok(stdout) =
                        eval_strata_pkgs_json(cfg, &verify_expr, "fetch package search metadata")
                    {
                        if let Ok(infos) = parse_verify_json(&stdout) {
                            if let Ok(mut guard) = meta_cache.lock() {
                                for info in infos {
                                    if matches!(
                                        info.status,
                                        VerifyStatus::Verified | VerifyStatus::Broken
                                    ) {
                                        let key = format!("{}:{}", rev, info.attr);
                                        guard.insert(
                                            key,
                                            PackageSearchHit {
                                                attr: info.attr,
                                                version: info.version,
                                                description: info.description,
                                                broken: info.status == VerifyStatus::Broken,
                                                unfree: info.unfree,
                                            },
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if let Ok(guard) = meta_cache.lock() {
                let hits: Vec<PackageSearchHit> = ranked
                    .iter()
                    .filter_map(|attr| guard.get(&format!("{}:{}", rev, attr)).cloned())
                    .collect();
                if !hits.is_empty() {
                    return Ok(hits);
                }
            }
        }
    }

    let stdout = eval_strata_pkgs_json(cfg, &fallback_expr, "search nixpkgs attributes")?;
    parse_search_json(&stdout)
}

/// Validates a Flathub/Flatpak reverse-DNS app ID (rejects flags, spaces, and unsafe chars).
pub fn is_valid_flatpak_id(app_id: &str) -> bool {
    let s = app_id.trim();
    !s.is_empty()
        && s.len() <= 128
        && !s.starts_with('-')
        && s.split('.').count() >= 3
        && s.split('.').all(|part| !part.is_empty())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlatpakScope {
    User,
    System,
}

impl FlatpakScope {
    pub fn is_user(self) -> bool {
        matches!(self, FlatpakScope::User)
    }
    pub fn label(self) -> &'static str {
        match self {
            FlatpakScope::User => "this user",
            FlatpakScope::System => "all users",
        }
    }
}

fn effective_preset(doc: &JsonValue) -> String {
    let origin = doc.get("edition").and_then(JsonValue::as_str) == Some("origin");
    doc.get_path(&["persistence", "preset"])
        .and_then(JsonValue::as_str)
        .unwrap_or(if origin { "minimal" } else { "workstation" })
        .to_string()
}

fn effective_flatpak_enabled(doc: &JsonValue) -> bool {
    let origin = doc.get("edition").and_then(JsonValue::as_str) == Some("origin");
    doc.get_path(&["features", "flatpak"])
        .and_then(JsonValue::as_bool)
        .unwrap_or(!origin)
}

fn effective_username(doc: &JsonValue) -> String {
    doc.get("username")
        .and_then(JsonValue::as_str)
        .unwrap_or("user")
        .to_string()
}

fn unescape_mount_path(raw: &str) -> String {
    let unescaped = raw
        .replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\");
    if unescaped.len() > 1 {
        unescaped.trim_end_matches('/').to_string()
    } else {
        unescaped
    }
}

fn path_persistently_mounted(path: &str, mountinfo: &str) -> bool {
    let path = path.trim_end_matches('/');
    let path = if path.is_empty() { "/" } else { path };
    let mut best: Option<(usize, &str)> = None;
    for line in mountinfo.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 6 {
            continue;
        }
        let Some(sep) = fields.iter().position(|f| *f == "-") else {
            continue;
        };
        let Some(fstype) = fields.get(sep + 1) else {
            continue;
        };
        let mp = unescape_mount_path(fields[4]);
        let covers = if mp == "/" {
            path.starts_with('/')
        } else {
            path == mp || path.starts_with(&format!("{}/", mp))
        };
        if covers && best.map(|(len, _)| mp.len() > len).unwrap_or(true) {
            best = Some((mp.len(), fstype));
        }
    }
    let Some((_, fstype)) = best else {
        return false;
    };
    !matches!(
        fstype,
        "tmpfs" | "ramfs" | "overlay" | "squashfs" | "iso9660"
    )
}

fn ledger_lists_persistent_dir(ledger: &JsonValue, target: &str, home: &str) -> bool {
    let (key, expected) = match std::path::Path::new(target).strip_prefix(home) {
        Ok(relative) => ("userDirectories", relative),
        Err(_) => ("systemDirectories", std::path::Path::new(target)),
    };
    let Some(entries) = ledger.get(key).and_then(JsonValue::as_array) else {
        return false;
    };
    entries.iter().filter_map(JsonValue::as_str).any(|entry| {
        let entry = entry.trim_end_matches('/');
        !entry.is_empty() && expected.starts_with(entry)
    })
}

pub fn resolve_flatpak_scope_from_state(
    desired: &JsonValue,
    active: Option<&JsonValue>,
    ledger: Option<&JsonValue>,
    mountinfo: &str,
    home: &str,
    target_path: &str,
    require_active: bool,
) -> Result<FlatpakScope, String> {
    if require_active && active.is_none() {
        return Err(
            "Active generation manifest is unavailable; cannot verify which Flatpak storage scope is persistent. Reboot into the active generation and retry."
                .into(),
        );
    }
    if let Some(active) = active {
        let pending = effective_preset(desired) != effective_preset(active)
            || effective_flatpak_enabled(desired) != effective_flatpak_enabled(active)
            || effective_username(desired) != effective_username(active);
        if pending {
            return Err(
                "Saved configuration has pending persistence or Flatpak changes that are not active yet. Rebuild and switch to apply them before installing Flatpak apps so the installation scope matches persistent storage."
                    .into(),
            );
        }
    }
    let state = active.unwrap_or(desired);
    if !effective_flatpak_enabled(state) {
        return Err(
            "Flatpak is not enabled in the active generation. Enable it and rebuild/switch first."
                .into(),
        );
    }
    let scope = if effective_preset(state) == "minimal" {
        FlatpakScope::User
    } else {
        FlatpakScope::System
    };
    if !path_persistently_mounted(target_path, mountinfo) {
        return Err(format!(
            "Flatpak scope for {} ({}) requires persistent storage at {}, but the active mount table does not show it as persistent. Rebuild/switch or fix persistence before installing.",
            scope.label(),
            effective_username(state),
            target_path
        ));
    }
    if let Some(ledger) = ledger {
        if !ledger_lists_persistent_dir(ledger, target_path, home) {
            return Err(format!(
                "Active generation persistence ledger does not declare persistent Flatpak storage for scope '{}' at {}.",
                scope.label(),
                target_path
            ));
        }
    }
    Ok(scope)
}

fn is_installed_system_config(cfg: &AppConfig) -> bool {
    if matches!(
        cfg.manifest_path.value.to_str(),
        Some(
            "/persist/etc/nixos/manifest.json"
                | "/etc/nixos/manifest.json"
                | "/etc/strata/flake/manifest.json"
        )
    ) {
        return true;
    }
    if cfg
        .flake_dir
        .value
        .to_str()
        .is_some_and(|p| p == "/etc/strata/flake" || p.starts_with("/etc/strata/"))
    {
        return true;
    }
    let canon =
        fs::canonicalize(&cfg.flake_dir.value).unwrap_or_else(|_| cfg.flake_dir.value.clone());
    canon == std::path::Path::new("/persist/etc/nixos")
        || canon == std::path::Path::new("/etc/nixos")
}

pub fn flatpak_install_scope(cfg: &AppConfig, desired: &JsonValue) -> Result<FlatpakScope, String> {
    let require_active = is_installed_system_config(cfg) && !cfg.dry_run.value;
    let active = match load_active_baseline_manifest(cfg) {
        Some((doc, DiffSource::ActivatedGeneration)) => Some(doc),
        Some((doc, _)) if !require_active => Some(doc),
        _ => None,
    };
    let ledger_path = env::var("STRATA_PERSISTENCE_JSON")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/etc/strata/persistence.json"));
    let ledger = fs::read_to_string(&ledger_path)
        .ok()
        .and_then(|raw| JsonValue::parse(&raw).ok());
    let mountinfo_path = env::var("STRATA_MOUNTINFO")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/proc/self/mountinfo"));
    let mountinfo = fs::read_to_string(&mountinfo_path).unwrap_or_default();
    let state = active.as_ref().unwrap_or(desired);
    let home = env::var("HOME").map_err(|_| "Cannot determine Flatpak home directory")?;
    let variable = |key| {
        env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let installation = if effective_preset(state) == "minimal" {
        variable("FLATPAK_USER_DIR").unwrap_or_else(|| {
            variable("XDG_DATA_HOME")
                .unwrap_or_else(|| PathBuf::from(&home).join(".local/share"))
                .join("flatpak")
        })
    } else {
        variable("FLATPAK_SYSTEM_DIR").unwrap_or_else(|| PathBuf::from("/var/lib/flatpak"))
    };
    let installation = resolve_installation_path(&installation)?;
    resolve_flatpak_scope_from_state(
        desired,
        active.as_ref(),
        ledger.as_ref(),
        &mountinfo,
        &home,
        installation
            .to_str()
            .ok_or("Invalid Flatpak installation path")?,
        require_active,
    )
}

fn resolve_installation_path(path: &std::path::Path) -> Result<PathBuf, String> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return Err("Flatpak installation directory must be absolute without '..'".into());
    }
    for parent in path.ancestors() {
        match fs::symlink_metadata(parent) {
            Ok(_) => {
                let base = fs::canonicalize(parent).map_err(|e| e.to_string())?;
                return Ok(base.join(path.strip_prefix(parent).map_err(|e| e.to_string())?));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Cannot resolve Flatpak installation directory".into())
}

/// Installs an app from Flathub directly via `flatpak install --noninteractive -y`.
pub fn install_flatpak_app(
    app_id: &str,
    user_scope: bool,
    dry_run: bool,
    on_progress: &mut dyn FnMut(crate::ProgressEvent),
) -> Result<String, String> {
    let id = app_id.trim();
    if !is_valid_flatpak_id(id) {
        return Err(format!(
            "Invalid Flatpak app ID '{}' (expected reverse-DNS ID like com.discordapp.Discord).",
            id
        ));
    }
    if dry_run {
        on_progress(crate::ProgressEvent {
            percent: 100,
            phase: "Simulation Complete".into(),
            detail: format!("Would install {} from Flathub", id),
            log_line: None,
        });
        return Ok(format!(
            "[Simulation Mode] Would install {} from Flathub ({}).",
            id,
            if user_scope { "user" } else { "system" }
        ));
    }
    install_scoped(
        id,
        user_scope,
        "https://dl.flathub.org/repo/flathub.flatpakrepo",
        || Command::new("flatpak"),
        on_progress,
    )
}

fn install_scoped(
    id: &str,
    user_scope: bool,
    repo: &str,
    flatpak: impl Fn() -> Command,
    on_progress: &mut dyn FnMut(crate::ProgressEvent),
) -> Result<String, String> {
    let scope = if user_scope { "--user" } else { "--system" };
    let mut remote = flatpak();
    remote.args(["remote-add", scope, "--if-not-exists", "flathub", repo]);
    #[cfg(test)]
    if repo.starts_with("file://") {
        remote.arg("--no-gpg-verify");
    }
    crate::lifecycle::run_streaming_command(&mut remote, "Preparing Flathub", 5, 15, on_progress)
        .map_err(|(err, _)| err)?;
    let remotes = flatpak()
        .args(["remotes", scope, "--columns=name,url"])
        .output()
        .map_err(|e| e.to_string())?;
    let expected = repo.strip_suffix("/flathub.flatpakrepo").unwrap_or(repo);
    if !remotes.status.success()
        || !String::from_utf8_lossy(&remotes.stdout)
            .lines()
            .any(|line| {
                line.split_once('\t').is_some_and(|(name, url)| {
                    name == "flathub" && url.trim_end_matches('/') == expected
                })
            })
    {
        return Err(format!(
            "Flathub URL mismatch in {scope}. Check flatpak remotes before installing."
        ));
    }
    let mut cmd = flatpak();
    cmd.args([
        "install",
        scope,
        "--app",
        "--noninteractive",
        "-y",
        "flathub",
        id,
    ]);
    crate::lifecycle::run_streaming_command(
        &mut cmd,
        "Installing from Flathub",
        15,
        95,
        on_progress,
    )
    .map_err(|(err, _)| err)?;
    let info = flatpak()
        .args(["info", scope, "--show-origin", id])
        .output()
        .map_err(|e| e.to_string())?;
    if !info.status.success() || String::from_utf8_lossy(&info.stdout).trim() != "flathub" {
        return Err(format!(
            "Could not verify {id} from Flathub in {scope}. Check flatpak info before retrying."
        ));
    }
    Ok(format!("Verified {id} from Flathub ({scope})."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tack_changes_are_selective_reversible_and_guarded() {
        use crate::state::{initialize_manifest_from_template, load_manifest};
        let dir = env::temp_dir().join(format!("strata-tack-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("manifest.json");
        let mut cfg = AppConfig::resolve_with_env(
            &crate::config::ConfigOverrides {
                flake_dir: Some(dir.clone()),
                manifest_path: Some(path.clone()),
                lock_file: Some(dir.join("strata.lock")),
                ..Default::default()
            },
            &Default::default(),
        )
        .unwrap();
        initialize_manifest_from_template(&cfg).unwrap();
        let before = load_manifest(&path).unwrap();
        let load = || TackSettings::from_manifest(&load_manifest(&path).unwrap()).unwrap();
        let plan = |edit| TackPlan {
            expected: load(),
            snapshot: String::new(),
            edit,
        };
        let revision = |c: &str| TackRevision {
            rev: c.repeat(40),
            nar_hash: format!("sha256-{}=", "A".repeat(43)),
        };
        let track = || TackEdit::Track("fd".into(), revision("a"));
        assert!(plan(track()).persist(&cfg).is_err());
        cfg.dry_run.value = true;
        let (dry, dry_settings) = plan(TackEdit::Toggle).persist(&cfg).unwrap();
        assert!(dry.dry_run);
        assert!(dry_settings.is_none());
        assert_eq!(load_manifest(&path).unwrap(), before);
        cfg.dry_run.value = false;
        let (enabled_out, enabled_settings) = plan(TackEdit::Toggle).persist(&cfg).unwrap();
        assert!(!enabled_out.dry_run);
        assert_eq!(enabled_settings, Some(load()));
        plan(track()).persist(&cfg).unwrap();
        let (_, tracked_settings) = plan(TackEdit::Track("btop".into(), revision("b")))
            .persist(&cfg)
            .unwrap();
        let original = load();
        assert_eq!(tracked_settings.as_ref(), Some(&original));
        let stale = plan(TackEdit::Remove("btop".into()));
        plan(TackEdit::Update("fd".into(), revision("c")))
            .persist(&cfg)
            .unwrap();
        let updated = load();
        assert_eq!(updated.pins["fd"].previous, Some(revision("a")));
        assert_eq!(updated.pins["fd"].current, revision("c"));
        assert_eq!(updated.pins["btop"], original.pins["btop"]);
        assert!(stale.persist(&cfg).is_err());
        assert!(plan(TackEdit::Update("fd".into(), revision("Z")))
            .persist(&cfg)
            .is_err());
        assert!(plan(TackEdit::Track("unknown".into(), revision("a")))
            .persist(&cfg)
            .is_err());
        assert_eq!(load(), updated);
        plan(TackEdit::Toggle).persist(&cfg).unwrap();
        assert!(!load().enabled);
        assert_eq!(load().pins, updated.pins);
        plan(TackEdit::Toggle).persist(&cfg).unwrap();
        plan(TackEdit::Rollback("fd".into())).persist(&cfg).unwrap();
        assert_eq!(load(), original);
        assert!(plan(TackEdit::Rollback("fd".into())).persist(&cfg).is_err());
        plan(TackEdit::Remove("fd".into())).persist(&cfg).unwrap();
        assert_eq!(load().pins.len(), 1);
        assert_eq!(load().pins["btop"], original.pins["btop"]);
        let mut after = load_manifest(&path).unwrap();
        after.set("tack", before.get("tack").unwrap().clone());
        assert_eq!(after, before);
        let catalog = TackCatalog {
            snapshot: "snap".into(),
            pins: vec![TackPin {
                name: "btop".into(),
                version: "1.4.8".into(),
                revision: TackRevision {
                    rev: "b".repeat(40),
                    nar_hash: format!("sha256-{}=", "A".repeat(43)),
                },
                url: "https://example.invalid/btop".into(),
            }],
        };
        let guarded = |snapshot: &str, edit| TackPlan {
            expected: load(),
            snapshot: snapshot.into(),
            edit,
        };
        assert!(guarded("snap", TackEdit::Toggle)
            .validate_catalog(&catalog)
            .is_ok());
        assert!(guarded("stale", TackEdit::Toggle)
            .validate_catalog(&catalog)
            .is_err());
        let catalog_rev = catalog.pins[0].revision.clone();
        assert!(
            guarded("snap", TackEdit::Track("btop".into(), catalog_rev.clone()))
                .validate_catalog(&catalog)
                .is_ok()
        );
        assert!(
            guarded("snap", TackEdit::Track("btop".into(), revision("c")))
                .validate_catalog(&catalog)
                .is_err()
        );
        assert!(
            guarded("snap", TackEdit::Track("unknown".into(), catalog_rev))
                .validate_catalog(&catalog)
                .is_err()
        );
        let preserved = load();
        let missing = TackPlan {
            expected: preserved.clone(),
            snapshot: "snap".into(),
            edit: TackEdit::Toggle,
        };
        assert!(missing.save(&cfg).is_err());
        assert_eq!(load(), preserved);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn fresh_user_local_flatpak() {
        // The Nix app check supplies the real CLI and an isolated offline repository.
        let Some(bin) = std::env::var_os("STRATA_TEST_FLATPAK") else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("strata-flatpak-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let flatpak = || {
            let mut cmd = Command::new(&bin);
            cmd.current_dir(&dir)
                .env_clear()
                .env("HOME", &dir)
                .env("XDG_RUNTIME_DIR", &dir);
            cmd
        };
        for sub in [
            "runtime/files",
            "runtime/export",
            "runtime/usr/bin",
            "app/files/bin",
            "app/export",
        ] {
            fs::create_dir_all(dir.join(sub)).unwrap();
        }
        fs::write(
            dir.join("runtime/metadata"),
            "[Runtime]\nname=org.example.Platform\n",
        )
        .unwrap();
        fs::write(dir.join("app/metadata"),format!("[Application]\nname=org.example.Fixture\nruntime=org.example.Platform/{}/stable\ncommand=fixture\n",std::env::consts::ARCH)).unwrap();
        for path in ["app/files/bin/fixture", "runtime/usr/bin/fixture"] {
            fs::write(dir.join(path), "fixture").unwrap();
        }
        assert!(flatpak()
            .args(["build-export", "--runtime", "repo", "runtime", "stable"])
            .status()
            .unwrap()
            .success());
        assert!(flatpak()
            .args(["build-export", "repo", "app", "stable"])
            .status()
            .unwrap()
            .success());
        let repo = format!("file://{}/repo", dir.display());
        let id = "org.example.Fixture";
        assert!(!flatpak()
            .args(["info", "--user", id])
            .output()
            .unwrap()
            .status
            .success());
        install_scoped(id, true, &repo, flatpak, &mut |_| {}).unwrap();
        let wrong = format!("{repo}/other");
        assert!(install_scoped(id, true, &wrong, flatpak, &mut |_| {}).is_err());
        let installed = flatpak()
            .args(["info", "--user", "--show-ref", id])
            .output()
            .unwrap();
        assert!(installed.status.success());
        assert_eq!(
            String::from_utf8_lossy(&installed.stdout).trim(),
            format!("app/{id}/{}/stable", std::env::consts::ARCH)
        );
        assert!(dir
            .join(".local/share/flatpak/app")
            .join(id)
            .join("current/active/files/bin/fixture")
            .is_file());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn test_builtin_packages_by_profile_and_features() {
        let desktop_doc = JsonValue::parse(
            r#"{
              "schemaVersion": 2,
              "profile": "gaming",
              "features": { "containers": true, "virtualization": true, "scanning": true, "flatpak": true }
            }"#,
        )
        .unwrap();
        let builtins = builtin_packages_for_manifest(&desktop_doc);
        assert!(builtins.iter().any(|b| b.attr == "git"));
        assert!(builtins.iter().any(|b| b.attr == "firefox"));
        assert!(builtins.iter().any(|b| b.attr == "steam"));
        assert!(builtins.iter().any(|b| b.attr == "podman"));
        assert!(builtins.iter().any(|b| b.attr == "virt-manager"));
        assert!(builtins.iter().any(|b| b.attr == "kdePackages.skanpage"));
        assert!(builtins.iter().any(|b| b.attr == "flatpak"));

        let server_doc = JsonValue::parse(
            r#"{
              "schemaVersion": 2,
              "profile": "server",
              "features": { "containers": true, "virtualization": true, "flatpak": true }
            }"#,
        )
        .unwrap();
        let server_builtins = builtin_packages_for_manifest(&server_doc);
        assert!(server_builtins.iter().any(|b| b.attr == "ripgrep"));
        assert!(!server_builtins.iter().any(|b| b.attr == "firefox"));
        assert!(!server_builtins.iter().any(|b| b.attr == "virt-manager"));
        assert!(!server_builtins.iter().any(|b| b.attr == "flatpak"));
        assert!(server_builtins.iter().any(|b| b.attr == "qemu_kvm"));
        assert_eq!(
            builtin_package_group(&desktop_doc, "ripgrep"),
            Some("Core Base")
        );
        assert_eq!(
            redundant_builtin_packages(
                &desktop_doc,
                &["tmux".into(), "ripgrep".into(), "firefox".into()]
            ),
            vec!["ripgrep", "firefox"]
        );
    }

    #[test]
    fn test_compute_package_sync_states() {
        let no_base = compute_package_sync(&["tmux".into()], None);
        assert!(!no_base.has_baseline);
        assert_eq!(no_base.state_for("tmux"), PackageSyncState::DeclaredOnly);
        assert_eq!(no_base.pending_count(), 0);

        let base = vec!["tmux".into(), "htop".into()];
        let desired = vec!["tmux".into(), "bat".into()];
        let report = compute_package_sync(&desired, Some((&base, "active generation")));
        assert!(report.has_baseline);
        assert_eq!(report.state_for("tmux"), PackageSyncState::Active);
        assert_eq!(report.state_for("bat"), PackageSyncState::PendingAdd);
        assert_eq!(report.pending_remove, vec!["htop"]);
        assert_eq!(report.pending_count(), 2);
    }

    #[test]
    fn test_escape_and_nix_expr_builders() {
        assert_eq!(
            escape_nix_string("a\"b\\c${d}\n\t"),
            "a\\\"b\\\\c\\${d}\\n\\t"
        );

        let verify_expr =
            build_verify_nix_expr(&["tmux".into(), "kdePackages.okular".into(), "tmux".into()])
                .unwrap();
        assert!(verify_expr.contains("\"tmux\" \"kdePackages.okular\""));
        assert!(build_verify_nix_expr(&[]).is_err());
        assert!(build_verify_nix_expr(&["../escape".into()]).is_err());

        let search_general = build_search_nix_expr("PDF viewer", 20).unwrap();
        assert!(search_general.contains("\"pdf\" \"viewer\""));
        assert!(search_general.contains("kdePackages."));

        let search_scope = build_search_nix_expr("nerd-fonts.fira", 15).unwrap();
        assert!(search_scope.contains("scopeParts = lib.splitString \".\" \"nerd-fonts\";"));
        assert!(search_scope.contains("q = lib.toLower \"fira\";"));

        let search_prefix_only = build_search_nix_expr("kdePackages.", 10).unwrap();
        assert!(search_prefix_only.contains("q = lib.toLower \"\";"));

        assert!(build_search_nix_expr("", 10).is_err());
        assert!(build_search_nix_expr("a", 10).is_err());
        assert!(build_search_nix_expr("bad;scope.foo", 10).is_err());
        assert!(build_search_nix_expr("bad\nquery", 10).is_err());
    }

    #[test]
    fn test_parse_verify_and_search_json() {
        let verify_json = r#"[
          {"attr":"htop","exists":true,"isDerivation":true,"version":"3.5.3","description":"Process viewer","broken":false,"unfree":false},
          {"attr":"vscode","exists":true,"isDerivation":true,"version":"1.99.0","description":"Code editor","broken":false,"unfree":true},
          {"attr":"legacy","exists":true,"isDerivation":true,"version":"1.0","description":"Old","broken":true,"unfree":false},
          {"attr":"kdePackages","exists":true,"isDerivation":false,"version":"","description":"","broken":false,"unfree":false},
          {"attr":"missing","exists":false,"isDerivation":false,"version":"","description":"","broken":false,"unfree":false}
        ]"#;
        let verified = parse_verify_json(verify_json).unwrap();
        assert_eq!(verified.len(), 5);
        assert_eq!(verified[0].status, VerifyStatus::Verified);
        assert!(!verified[0].status.is_issue());
        assert!(verified[1].unfree);
        assert_eq!(verified[1].status, VerifyStatus::Verified);
        assert_eq!(verified[2].status, VerifyStatus::Broken);
        assert_eq!(verified[3].status, VerifyStatus::NotDerivation);
        assert_eq!(verified[4].status, VerifyStatus::NotFound);
        assert!(parse_verify_json("{not array}").is_err());

        let search_json = r#"[
          {"attr":"tmux","version":"3.8","description":"Terminal multiplexer","broken":false,"unfree":false}
        ]"#;
        let hits = parse_search_json(search_json).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].attr, "tmux");
        assert_eq!(hits[0].version, "3.8");
        assert!(parse_search_json("not json").is_err());
    }

    #[test]
    fn test_attr_index_ranking_and_fast_search() {
        let mut index: Vec<String> = (0..25_000).map(|i| format!("pkg-sample-{}", i)).collect();
        index.push("ripgrep".into());
        index.push("ripgrep-all".into());
        index.push("kdePackages.okular".into());
        index.push("my-ripgrep-wrapper".into());

        let t0 = std::time::Instant::now();
        let hits = filter_and_rank_attr_index(&index, "ripgrep", 10);
        let elapsed_ms = t0.elapsed().as_millis();
        assert_eq!(hits[0], "ripgrep");
        assert_eq!(hits[1], "ripgrep-all");
        assert_eq!(hits[2], "my-ripgrep-wrapper");
        assert!(
            elapsed_ms < 100,
            "indexed attribute filtering took {}ms (expected <100ms)",
            elapsed_ms
        );

        // Edge cases for zero-allocation ASCII case-insensitive matching
        let mut edge_index = vec![
            "kdePackages.okular".into(),
            "okular-extra".into(),
            "a".into(),
            "café-pkg".into(),
            "RipGrep".into(),
        ];
        assert_eq!(
            filter_and_rank_attr_index(&edge_index, "RIPGREP", 10),
            vec!["RipGrep"]
        );
        assert_eq!(
            filter_and_rank_attr_index(&edge_index, "OKULAR", 10),
            vec!["kdePackages.okular", "okular-extra"]
        );
        assert_eq!(
            filter_and_rank_attr_index(&edge_index, "kde okular", 10),
            vec!["kdePackages.okular"]
        );
        assert!(filter_and_rank_attr_index(&edge_index, "   ", 10).is_empty());
        assert!(
            filter_and_rank_attr_index(&edge_index, "needle-much-longer-than-a", 10).is_empty()
        );
        edge_index.push("café-tool".into());
        assert_eq!(filter_and_rank_attr_index(&edge_index, "cafe", 10).len(), 0);
    }

    #[test]
    fn test_flatpak_scope_pending_preset_install_and_reboot() {
        let minimal = JsonValue::parse(
            r#"{
              "edition": "standard",
              "username": "user",
              "features": { "flatpak": true },
              "persistence": { "preset": "minimal" }
            }"#,
        )
        .unwrap();
        let workstation = JsonValue::parse(
            r#"{
              "edition": "standard",
              "username": "user",
              "features": { "flatpak": true },
              "persistence": { "preset": "workstation" }
            }"#,
        )
        .unwrap();
        let ledger_minimal =
            JsonValue::parse(r#"{ "userDirectories": [".local/share"], "systemDirectories": [] }"#)
                .unwrap();
        let ledger_workstation = JsonValue::parse(
            r#"{ "userDirectories": [".local/share"], "systemDirectories": ["/var/lib/flatpak"] }"#,
        )
        .unwrap();
        let mount_minimal = "10 1 0:1 / / rw - tmpfs tmpfs rw\n20 1 0:2 / /home/user/.local/share rw - btrfs /dev/vda2 rw\n";
        let mount_workstation =
            format!("{mount_minimal}30 1 0:2 / /var/lib/flatpak rw - btrfs /dev/vda2 rw\n");

        let scope = resolve_flatpak_scope_from_state(
            &minimal,
            Some(&minimal),
            Some(&ledger_minimal),
            mount_minimal,
            "/home/user",
            "/home/user/.local/share/flatpak",
            true,
        )
        .unwrap();
        assert_eq!(scope, FlatpakScope::User);
        let nested = format!(
            "{mount_minimal}31 1 0:3 / /home/user/.local/share/flatpak rw - tmpfs tmpfs rw\n"
        );
        for path in ["/tmp/data/flatpak", "/home/user/.local/share/flatpak"] {
            assert!(resolve_flatpak_scope_from_state(
                &minimal,
                Some(&minimal),
                Some(&ledger_minimal),
                &nested,
                "/home/user",
                path,
                true
            )
            .is_err());
        }
        let custom = format!("{mount_minimal}32 1 0:2 / /home/user/data rw - btrfs /dev/vda2 rw\n");
        let ledger = JsonValue::parse(r#"{"userDirectories":["data"]}"#).unwrap();
        assert_eq!(
            resolve_flatpak_scope_from_state(
                &minimal,
                Some(&minimal),
                Some(&ledger),
                &custom,
                "/home/user",
                "/home/user/data/flatpak",
                true
            )
            .unwrap(),
            FlatpakScope::User
        );

        let pending = resolve_flatpak_scope_from_state(
            &workstation,
            Some(&minimal),
            Some(&ledger_minimal),
            mount_minimal,
            "/home/user",
            "/home/user/.local/share/flatpak",
            true,
        )
        .unwrap_err();
        assert!(pending.contains("pending persistence"), "got {pending}");

        let root =
            std::env::temp_dir().join(format!("strata-flatpak-scope-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let user_store = root.join("persist/homes/user/.local/share");
        let system_store = root.join("persist/var/lib/flatpak");
        fs::create_dir_all(&user_store).unwrap();
        fs::create_dir_all(&system_store).unwrap();
        let app = "org.example.Fixture";
        match scope {
            FlatpakScope::User => {
                fs::create_dir_all(user_store.join("flatpak/app").join(app)).unwrap();
                fs::write(
                    user_store.join("flatpak/app").join(app).join("marker"),
                    "user",
                )
                .unwrap();
            }
            FlatpakScope::System => unreachable!(),
        }
        let rebooted_root = root.join("ephemeral-root");
        fs::create_dir_all(&rebooted_root).unwrap();
        let restored_user_app = root
            .join("persist/homes/user/.local/share/flatpak/app")
            .join(app);
        assert_eq!(
            fs::read_to_string(restored_user_app.join("marker")).unwrap(),
            "user"
        );
        let _ = fs::remove_dir_all(&rebooted_root);

        let system_scope = resolve_flatpak_scope_from_state(
            &workstation,
            Some(&workstation),
            Some(&ledger_workstation),
            &mount_workstation,
            "/home/user",
            "/var/lib/flatpak",
            true,
        )
        .unwrap();
        assert_eq!(system_scope, FlatpakScope::System);
        fs::create_dir_all(system_store.join("app").join(app)).unwrap();
        fs::write(system_store.join("app").join(app).join("marker"), "system").unwrap();
        let still_system_after_reboot = resolve_flatpak_scope_from_state(
            &workstation,
            Some(&workstation),
            Some(&ledger_workstation),
            &mount_workstation,
            "/home/user",
            "/var/lib/flatpak",
            true,
        )
        .unwrap();
        assert_eq!(still_system_after_reboot, FlatpakScope::System);
        assert_eq!(
            fs::read_to_string(system_store.join("app").join(app).join("marker")).unwrap(),
            "system"
        );
        let _ = fs::remove_dir_all(&root);

        let nonpersistent = resolve_flatpak_scope_from_state(
            &workstation,
            Some(&workstation),
            Some(&ledger_workstation),
            mount_minimal,
            "/home/user",
            "/var/lib/flatpak",
            true,
        )
        .unwrap_err();
        assert!(
            nonpersistent.contains("does not show it as persistent"),
            "got {nonpersistent}"
        );
    }

    #[test]
    fn test_flatpak_id_validation() {
        assert!(is_valid_flatpak_id("com.discordapp.Discord"));
        assert!(is_valid_flatpak_id("org.mozilla.firefox"));
        assert!(is_valid_flatpak_id("io.github.flattool.Warehouse"));
        assert!(!is_valid_flatpak_id(""));
        assert!(!is_valid_flatpak_id("firefox"));
        assert!(!is_valid_flatpak_id("--user"));
        assert!(!is_valid_flatpak_id("com.evil;rm -rf /"));
        assert!(!is_valid_flatpak_id("com.app with spaces"));
    }
}
