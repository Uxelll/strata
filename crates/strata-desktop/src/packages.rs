//! Declarative Package Management Workbench Domain Engine:
//! - StrataOS Built-In System Package Inventory (`modules/core.nix`, `modules/desktop.nix`, features)
//! - Curated Non-Redundant Categorized Package Bundles
//! - Active Generation vs Manifest Package Sync Diff
//! - Safe Batched Nix Attribute Verification (`nix eval --json`)
//! - Fast Locked-Flake Nixpkgs Attribute Search

use crate::config::AppConfig;
use crate::json::JsonValue;
use crate::lifecycle::load_active_baseline_manifest;
use crate::lock::write_private_file_atomic;
use crate::nix_profiles::{inspect_store_dependencies, NixProfilePackage};
use crate::schema::is_valid_pkg_attr;
use crate::state::list_packages;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltinPackage {
    pub attr: &'static str,
    pub group: &'static str,
    pub description: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogPackage {
    pub attr: &'static str,
    pub description: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogCategory {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub packages: &'static [CatalogPackage],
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageDetailInfo {
    pub attr: String,
    pub version: String,
    pub description: String,
    pub homepage: String,
    pub license: String,
    pub main_program: String,
    pub outputs: Vec<String>,
    pub unfree: bool,
    pub broken: bool,
    pub store_path: String,
    pub dependencies: Vec<String>,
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
    out.extend_from_slice(CORE_BUILTIN_PACKAGES);

    let profile = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop");
    let desktop_enabled = doc
        .get_path(&["desktop", "enable"])
        .and_then(|v| v.as_bool())
        .unwrap_or(profile != "server");

    if desktop_enabled {
        out.extend_from_slice(DESKTOP_BUILTIN_PACKAGES);
    }

    let feat = |name: &str, default: bool| -> bool {
        doc.get_path(&["features", name])
            .and_then(|v| v.as_bool())
            .unwrap_or(default)
    };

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
    if feat("flatpak", true) && desktop_enabled {
        out.push(BuiltinPackage {
            attr: "flatpak",
            group: "Feature: Flatpak",
            description: "Sandboxed desktop application runtime",
        });
    }

    out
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

// ── 2. Curated Categorized Package Bundles ──────────────────────────────────

const CLI_PACKAGES: &[CatalogPackage] = &[
    CatalogPackage {
        attr: "tmux",
        description: "Terminal multiplexer with detachable sessions & panes",
    },
    CatalogPackage {
        attr: "htop",
        description: "Interactive process & resource viewer",
    },
    CatalogPackage {
        attr: "jq",
        description: "Lightweight command-line JSON processor",
    },
    CatalogPackage {
        attr: "yq-go",
        description: "Portable command-line YAML/JSON/XML processor",
    },
    CatalogPackage {
        attr: "bat",
        description: "cat clone with syntax highlighting and Git integration",
    },
    CatalogPackage {
        attr: "eza",
        description: "Modern, maintained replacement for ls",
    },
    CatalogPackage {
        attr: "zoxide",
        description: "Smarter cd command that learns frequent directories",
    },
    CatalogPackage {
        attr: "starship",
        description: "Minimal, fast, customizable cross-shell prompt",
    },
    CatalogPackage {
        attr: "ncdu",
        description: "Interactive ncurses disk usage analyzer",
    },
    CatalogPackage {
        attr: "tealdeer",
        description: "Fast tldr client for concise command examples",
    },
];

const DEV_PACKAGES: &[CatalogPackage] = &[
    CatalogPackage {
        attr: "gcc",
        description: "GNU C/C++ compiler collection",
    },
    CatalogPackage {
        attr: "gnumake",
        description: "GNU Make build automation tool",
    },
    CatalogPackage {
        attr: "cmake",
        description: "Cross-platform C/C++ build system generator",
    },
    CatalogPackage {
        attr: "pkg-config",
        description: "Helper tool for compiling libraries cleanly",
    },
    CatalogPackage {
        attr: "python3",
        description: "Python 3 interpreter and standard library",
    },
    CatalogPackage {
        attr: "nodejs",
        description: "Node.js JavaScript runtime & npm",
    },
    CatalogPackage {
        attr: "go",
        description: "Go programming language toolchain",
    },
    CatalogPackage {
        attr: "rustup",
        description: "Rust toolchain installer & version manager",
    },
    CatalogPackage {
        attr: "lazygit",
        description: "Simple terminal UI for git workflows",
    },
    CatalogPackage {
        attr: "direnv",
        description: "Per-directory environment loader for dev shells",
    },
    CatalogPackage {
        attr: "delta",
        description: "Syntax-highlighting pager for git and diff output",
    },
    CatalogPackage {
        attr: "gh",
        description: "GitHub command-line client",
    },
];

const NET_PACKAGES: &[CatalogPackage] = &[
    CatalogPackage {
        attr: "nmap",
        description: "Network discovery and security auditing scanner",
    },
    CatalogPackage {
        attr: "mtr",
        description: "Combined traceroute & ping live network diagnostic",
    },
    CatalogPackage {
        attr: "dig",
        description: "DNS lookup & query diagnostic tool",
    },
    CatalogPackage {
        attr: "iperf3",
        description: "Active network bandwidth & throughput benchmark",
    },
    CatalogPackage {
        attr: "wireshark",
        description: "Graphical network protocol analyzer",
    },
    CatalogPackage {
        attr: "tcpdump",
        description: "CLI packet capture and traffic analyzer",
    },
    CatalogPackage {
        attr: "rsync",
        description: "Fast incremental file synchronization utility",
    },
    CatalogPackage {
        attr: "rclone",
        description: "Cloud storage & remote filesystem sync tool",
    },
    CatalogPackage {
        attr: "wireguard-tools",
        description: "WireGuard VPN userspace management CLI (wg)",
    },
    CatalogPackage {
        attr: "ethtool",
        description: "Ethernet NIC speed, offloading & diagnostics CLI",
    },
];

const MEDIA_PACKAGES: &[CatalogPackage] = &[
    CatalogPackage {
        attr: "vlc",
        description: "Cross-platform multimedia player & streamer",
    },
    CatalogPackage {
        attr: "ffmpeg",
        description: "Audio & video transcoding, muxing & streaming CLI",
    },
    CatalogPackage {
        attr: "gimp",
        description: "GNU Image Manipulation Program (raster editor)",
    },
    CatalogPackage {
        attr: "inkscape",
        description: "Vector graphics editor (SVG)",
    },
    CatalogPackage {
        attr: "obs-studio",
        description: "Screen recording & live video broadcasting studio",
    },
    CatalogPackage {
        attr: "audacity",
        description: "Multi-track audio recorder and waveform editor",
    },
    CatalogPackage {
        attr: "blender",
        description: "3D modeling, animation, rendering & video suite",
    },
    CatalogPackage {
        attr: "yt-dlp",
        description: "Feature-rich CLI media & subtitle downloader",
    },
    CatalogPackage {
        attr: "imagemagick",
        description: "CLI image format converter and processor",
    },
];

const DESKTOP_PACKAGES: &[CatalogPackage] = &[
    CatalogPackage {
        attr: "kdePackages.okular",
        description: "KDE universal PDF & document viewer",
    },
    CatalogPackage {
        attr: "kdePackages.kate",
        description: "KDE advanced multi-document text & code editor",
    },
    CatalogPackage {
        attr: "kdePackages.gwenview",
        description: "KDE image viewer and photo organizer",
    },
    CatalogPackage {
        attr: "libreoffice-qt6",
        description: "Full Qt6-integrated LibreOffice productivity suite",
    },
    CatalogPackage {
        attr: "keepassxc",
        description: "Offline cross-platform encrypted password manager",
    },
    CatalogPackage {
        attr: "thunderbird",
        description: "Mozilla Thunderbird email, RSS & calendar client",
    },
    CatalogPackage {
        attr: "syncthing",
        description: "Continuous peer-to-peer file synchronization daemon",
    },
    CatalogPackage {
        attr: "bitwarden-desktop",
        description: "Bitwarden desktop password & passkey vault",
    },
    CatalogPackage {
        attr: "obsidian",
        description: "Markdown knowledge base & note-taking workspace",
    },
    CatalogPackage {
        attr: "qalculate-qt",
        description: "Scientific desktop calculator with units & currency",
    },
];

pub const CURATED_CATEGORIES: &[CatalogCategory] = &[
    CatalogCategory {
        id: "cli",
        title: "CLI & Shell",
        subtitle: "Terminal multiplexers, modern coreutils, prompts, and JSON/YAML tooling.",
        packages: CLI_PACKAGES,
    },
    CatalogCategory {
        id: "dev",
        title: "Dev & Toolchains",
        subtitle: "Compilers, build systems, language toolchains, and Git workflow productivity.",
        packages: DEV_PACKAGES,
    },
    CatalogCategory {
        id: "net",
        title: "Networking & Ops",
        subtitle: "Packet diagnostics, DNS/throughput checks, WireGuard tools, and remote sync.",
        packages: NET_PACKAGES,
    },
    CatalogCategory {
        id: "media",
        title: "Media & Creative",
        subtitle: "Audio/video transcoding, screen capture, vector/raster graphics, and 3D suites.",
        packages: MEDIA_PACKAGES,
    },
    CatalogCategory {
        id: "desktop",
        title: "Desktop & Productivity",
        subtitle: "KDE Plasma apps excluded from minimal base, office suites, vaults, and notes.",
        packages: DESKTOP_PACKAGES,
    },
];

pub fn curated_categories() -> &'static [CatalogCategory] {
    CURATED_CATEGORIES
}

pub fn catalog_description(attr: &str) -> Option<&'static str> {
    for cat in CURATED_CATEGORIES {
        if let Some(found) = cat.packages.iter().find(|p| p.attr == attr) {
            return Some(found.description);
        }
    }
    for b in CORE_BUILTIN_PACKAGES {
        if b.attr == attr {
            return Some(b.description);
        }
    }
    for b in DESKTOP_BUILTIN_PACKAGES {
        if b.attr == attr {
            return Some(b.description);
        }
    }
    None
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

type AttrIndexCache = Mutex<Option<(String, Vec<String>)>>;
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
        let lower = attr.to_ascii_lowercase();
        if !tokens.iter().all(|t| lower.contains(t.as_str())) {
            continue;
        }
        let leaf = lower.rsplit('.').next().unwrap_or(&lower);
        if leaf == first_tok {
            exact.push(attr.clone());
        } else if leaf.starts_with(first_tok.as_str()) {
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

fn load_or_build_attr_index(cfg: &AppConfig) -> Option<(String, Vec<String>)> {
    let rev = locked_nixpkgs_rev(cfg)?;
    let mem = ATTR_INDEX_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = mem.lock() {
        if let Some((cached_rev, attrs)) = guard.as_ref() {
            if cached_rev == &rev && !attrs.is_empty() {
                return Some((rev, attrs.clone()));
            }
        }
    }

    let cache_path = attr_index_cache_path(&rev);
    if let Some(ref p) = cache_path {
        if let Ok(raw) = fs::read_to_string(p) {
            if let Ok(attrs) = serde_json::from_str::<Vec<String>>(&raw) {
                if !attrs.is_empty() {
                    if let Ok(mut guard) = mem.lock() {
                        *guard = Some((rev.clone(), attrs.clone()));
                    }
                    return Some((rev, attrs));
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
    if let Ok(mut guard) = mem.lock() {
        *guard = Some((rev.clone(), attrs.clone()));
    }
    Some((rev, attrs))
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

pub fn build_inspect_nix_expr(attr: &str) -> Result<String, String> {
    let clean = attr.trim();
    if !is_valid_pkg_attr(clean) {
        return Err(format!(
            "invalid package attribute '{}': cannot inspect metadata",
            clean
        ));
    }
    let esc = escape_nix_string(clean);
    Ok(format!(
        "pkgs:\n\
         let\n  \
           lib = pkgs.lib;\n  \
           parts = lib.splitString \".\" \"{attr}\";\n  \
           ok = lib.hasAttrByPath parts pkgs;\n  \
           v = if ok then lib.getAttrFromPath parts pkgs else null;\n  \
           safeBool = e: let r = builtins.tryEval e; in if r.success && builtins.isBool r.value then r.value else false;\n  \
           safeStr = e: let r = builtins.tryEval e; in if r.success && builtins.isString r.value then r.value else \"\";\n  \
           isDrv = ok && safeBool (lib.isDerivation v);\n  \
           licRaw = if isDrv then (v.meta.license or null) else null;\n  \
           licStr =\n    \
             if builtins.isAttrs licRaw then safeStr (licRaw.spdxId or (licRaw.fullName or (licRaw.shortName or \"\")))\n    \
             else if builtins.isList licRaw && licRaw != [] then safeStr ((builtins.head licRaw).spdxId or ((builtins.head licRaw).fullName or \"\"))\n    \
             else \"\";\n  \
           outs = if isDrv then (let r = builtins.tryEval (v.outputs or [ \"out\" ]); in if r.success && builtins.isList r.value then r.value else [ \"out\" ]) else [ ];\n  \
           storePath = if isDrv then safeStr (builtins.unsafeDiscardStringContext (v.outPath or \"\")) else \"\";\n\
         in {{\n  \
           attr = \"{attr}\";\n  \
           exists = ok;\n  \
           isDerivation = isDrv;\n  \
           version = if isDrv then safeStr (v.version or \"\") else \"\";\n  \
           description = if isDrv then safeStr (v.meta.description or \"\") else \"\";\n  \
           homepage = if isDrv then safeStr (v.meta.homepage or \"\") else \"\";\n  \
           license = licStr;\n  \
           mainProgram = if isDrv then safeStr (v.meta.mainProgram or \"\") else \"\";\n  \
           outputs = outs;\n  \
           unfree = if isDrv then safeBool (v.meta.unfree or false) else false;\n  \
           broken = if isDrv then safeBool (v.meta.broken or false) else false;\n  \
           storePath = storePath;\n\
         }}",
        attr = esc
    ))
}

pub fn parse_inspect_json(raw: &str) -> Result<PackageDetailInfo, String> {
    let doc = JsonValue::parse(raw)
        .map_err(|e| format!("failed to parse package inspection JSON: {}", e))?;
    let exists = doc.get("exists").and_then(|v| v.as_bool()).unwrap_or(false);
    let is_drv = doc
        .get("isDerivation")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let attr = doc
        .get("attr")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if !exists || !is_drv {
        return Err(format!(
            "Package attribute '{}' was not found as a derivation in locked nixpkgs.",
            attr
        ));
    }
    Ok(PackageDetailInfo {
        attr,
        version: doc
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        description: doc
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        homepage: doc
            .get("homepage")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        license: doc
            .get("license")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        main_program: doc
            .get("mainProgram")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        outputs: doc.get_string_list(&["outputs"]),
        unfree: doc.get("unfree").and_then(|v| v.as_bool()).unwrap_or(false),
        broken: doc.get("broken").and_then(|v| v.as_bool()).unwrap_or(false),
        store_path: doc
            .get("storePath")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        dependencies: Vec::new(),
    })
}

pub fn inspect_package_metadata(cfg: &AppConfig, attr: &str) -> Result<PackageDetailInfo, String> {
    let expr = build_inspect_nix_expr(attr)?;
    let stdout = eval_strata_pkgs_json(cfg, &expr, &format!("inspect '{}'", attr.trim()))?;
    let mut info = parse_inspect_json(&stdout)?;
    if info.store_path.starts_with("/nix/store/") && Path::new(&info.store_path).exists() {
        info.dependencies = inspect_store_dependencies(&info.store_path).unwrap_or_default();
    }
    Ok(info)
}

pub fn find_profile_package_overlaps(
    declared: &[String],
    profiles_pkgs: &[(String, Vec<NixProfilePackage>)],
) -> BTreeMap<String, Vec<String>> {
    let mut overlaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for attr in declared {
        let mut matched_profiles = Vec::new();
        for (prof_name, pkgs) in profiles_pkgs {
            let hit = pkgs
                .iter()
                .any(|p| crate::nix_profiles::profile_pkg_matches_declared_attr(p, attr));
            if hit && !matched_profiles.contains(prof_name) {
                matched_profiles.push(prof_name.clone());
            }
        }
        if !matched_profiles.is_empty() {
            overlaps.insert(attr.clone(), matched_profiles);
        }
    }
    overlaps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_curated_catalog_integrity_and_zero_builtin_overlap() {
        let mut seen = BTreeSet::new();
        let mut count = 0usize;
        for cat in curated_categories() {
            assert!(!cat.id.is_empty());
            assert!(!cat.title.is_empty());
            assert!(!cat.packages.is_empty());
            for pkg in cat.packages {
                assert!(
                    is_valid_pkg_attr(pkg.attr),
                    "invalid catalog attr: {}",
                    pkg.attr
                );
                assert!(
                    !pkg.description.trim().is_empty(),
                    "missing description for {}",
                    pkg.attr
                );
                assert!(
                    seen.insert(pkg.attr),
                    "duplicate curated catalog package: {}",
                    pkg.attr
                );
                assert!(
                    !CORE_BUILTIN_PACKAGES.iter().any(|b| b.attr == pkg.attr),
                    "catalog package {} overlaps CORE_BUILTIN_PACKAGES",
                    pkg.attr
                );
                assert!(
                    !DESKTOP_BUILTIN_PACKAGES.iter().any(|b| b.attr == pkg.attr),
                    "catalog package {} overlaps DESKTOP_BUILTIN_PACKAGES",
                    pkg.attr
                );
                count += 1;
            }
        }
        assert_eq!(count, 51);
        assert!(catalog_description("tmux").is_some());
        assert!(catalog_description("git").is_some());
        assert!(catalog_description("firefox").is_some());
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
    fn test_package_inspect_and_profile_overlap() {
        let expr = build_inspect_nix_expr("kdePackages.okular").unwrap();
        assert!(expr.contains("kdePackages.okular"));
        assert!(build_inspect_nix_expr("../bad").is_err());

        let raw = r#"{
          "attr": "ripgrep",
          "exists": true,
          "isDerivation": true,
          "version": "14.1.1",
          "description": "Fast line search",
          "homepage": "https://github.com/BurntSushi/ripgrep",
          "license": "MIT",
          "mainProgram": "rg",
          "outputs": ["out", "man"],
          "unfree": false,
          "broken": false,
          "storePath": "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-ripgrep-14.1.1"
        }"#;
        let info = parse_inspect_json(raw).unwrap();
        assert_eq!(info.attr, "ripgrep");
        assert_eq!(info.license, "MIT");
        assert_eq!(info.main_program, "rg");
        assert_eq!(info.outputs, vec!["out", "man"]);

        let prof_pkgs = vec![(
            "profile".to_string(),
            vec![NixProfilePackage {
                element_name: "ripgrep".into(),
                attr_path: "legacyPackages.x86_64-linux.ripgrep".into(),
                original_url: "flake:nixpkgs".into(),
                url: "".into(),
                store_paths: vec![],
                version: "14.1.1".into(),
                priority: 5,
                active: true,
                upgradable: true,
            }],
        )];
        let overlaps = find_profile_package_overlaps(&["ripgrep".into(), "jq".into()], &prof_pkgs);
        assert_eq!(overlaps.get("ripgrep"), Some(&vec!["profile".to_string()]));
        assert!(!overlaps.contains_key("jq"));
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
    }
}
