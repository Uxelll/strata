//! Comprehensive System Health Diagnostics, Stateless Drift Auditor, and Hardware Suggestion Engine
//! (`strata doctor` and `strata audit`).

use crate::config::CliConfig;
use crate::json::JsonValue;
use crate::schema::validate_manifest;
use crate::state::load_manifest;
use crate::{EXIT_FAILURE, EXIT_OK};
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const DEFAULT_PERSISTED_USER_DIRS: &[&str] = &[
    "Desktop",
    "Documents",
    "Downloads",
    "Music",
    "Pictures",
    "Videos",
    "Projects",
    ".ssh",
    ".gnupg",
    ".local/share/keyrings",
    ".local/share/direnv",
    ".local/share/zoxide",
    ".local/share/nvim",
    ".local/share/flatpak",
    ".local/share/Steam",
    ".local/share/PrismLauncher",
    ".local/share/containers",
    ".config/strata",
    ".config/BraveSoftware",
    ".config/kitty",
    ".config/nvim",
    ".config/btop",
    ".config/mpv",
    ".config/fastfetch",
    ".config/gtk-3.0",
    ".config/gtk-4.0",
    ".var",
    ".mozilla",
    ".steam",
    ".cargo",
    ".rustup",
    ".cache/mesa_shader_cache",
    ".cache/mesa_shader_cache_db",
    ".cache/nvidia",
    ".cache/dxvk",
    ".cache/vkd3d-proton",
    ".cache/nix",
];

const DEFAULT_PERSISTED_USER_FILES: &[&str] = &[
    ".zsh_history",
    ".bash_history",
    ".gitconfig",
    ".config/kdeglobals",
    ".config/kwinrc",
    ".config/kscreenlockerrc",
    ".config/kcminputrc",
    ".config/kglobalshortcutsrc",
    ".config/kxkbrc",
    ".config/plasma-org.kde.plasma.desktop-appletsrc",
    ".config/plasmashellrc",
    ".config/dolphinrc",
    ".config/konsolerc",
    ".config/baloofilerc",
];

#[derive(Clone, Debug)]
pub struct CheckItem {
    pub category: &'static str,
    pub name: String,
    pub status: &'static str, // "ok" | "warn" | "fail"
    pub detail: String,
}

pub fn cmd_doctor(cfg: &CliConfig, args: &[String], is_audit: bool) -> i32 {
    let check_only = args.iter().any(|a| a == "--check");
    let show_suggest = args.iter().any(|a| a == "--suggest") || is_audit;
    let strict = args.iter().any(|a| a == "--strict") || check_only;

    let mut checks: Vec<CheckItem> = Vec::new();
    let mut suggestions: Vec<String> = Vec::new();

    // 1. Manifest & Schema v2 validation
    let doc_opt = match load_manifest(&cfg.manifest_path.value) {
        Ok(doc) => {
            match validate_manifest(&doc) {
                Ok(()) => checks.push(CheckItem {
                    category: "manifest",
                    name: "manifest_schema".into(),
                    status: "ok",
                    detail: format!(
                        "{} passes Schema v2 validation",
                        cfg.manifest_path.value.display()
                    ),
                }),
                Err(errs) => {
                    checks.push(CheckItem {
                        category: "manifest",
                        name: "manifest_schema".into(),
                        status: "fail",
                        detail: format!("validation errors: {}", errs.join("; ")),
                    });
                    suggestions.push("Run `strata settings` to fix manifest validation errors.".into());
                }
            }
            Some(doc)
        }
        Err(e) => {
            checks.push(CheckItem {
                category: "manifest",
                name: "manifest_schema".into(),
                status: "fail",
                detail: e,
            });
            suggestions.push("Run `strata setup` to initialize a valid manifest.json.".into());
            None
        }
    };

    // 2. Mounts & Stateless Topology
    let mounts_raw = fs::read_to_string("/proc/mounts").unwrap_or_default();
    let root_fstype = find_mount_fstype(&mounts_raw, "/").unwrap_or("unknown");
    if root_fstype == "tmpfs" {
        checks.push(CheckItem {
            category: "mounts",
            name: "ephemeral_root".into(),
            status: "ok",
            detail: "/ is mounted as ephemeral tmpfs".into(),
        });
    } else {
        checks.push(CheckItem {
            category: "mounts",
            name: "ephemeral_root".into(),
            status: "warn",
            detail: format!("/ is mounted as '{}' (expected tmpfs on deployed target)", root_fstype),
        });
    }

    let persist_str = cfg.persist_root.value.display().to_string();
    if cfg.persist_root.value.exists() {
        let pfst = find_mount_fstype(&mounts_raw, &persist_str).unwrap_or("dir");
        checks.push(CheckItem {
            category: "mounts",
            name: "persist_mount".into(),
            status: "ok",
            detail: format!("{} is present ({})", persist_str, pfst),
        });
    } else {
        checks.push(CheckItem {
            category: "mounts",
            name: "persist_mount".into(),
            status: "warn",
            detail: format!("{} does not exist on this host", persist_str),
        });
    }

    // 3. Persistence & Unpersisted $HOME Drift
    let user = doc_opt
        .as_ref()
        .and_then(|d| d.get("username").and_then(|v| v.as_str()))
        .unwrap_or("user");
    let passwd_path = cfg
        .persist_root
        .value
        .join("secrets")
        .join(format!("{}.passwd", user));
    if passwd_path.exists() {
        let mode = fs::metadata(&passwd_path)
            .map(|m| m.permissions().mode() & 0o777)
            .unwrap_or(0);
        if mode == 0o600 {
            checks.push(CheckItem {
                category: "persistence",
                name: "secret_passwd_mode".into(),
                status: "ok",
                detail: format!("{} has strict 0600 permissions", passwd_path.display()),
            });
        } else {
            checks.push(CheckItem {
                category: "persistence",
                name: "secret_passwd_mode".into(),
                status: "fail",
                detail: format!(
                    "{} has insecure mode {:04o} (expected 0600)",
                    passwd_path.display(),
                    mode
                ),
            });
            suggestions.push(format!("Run `chmod 0600 {}`", passwd_path.display()));
        }
    }

    let unpersisted = scan_unpersisted_home(doc_opt.as_ref());
    if unpersisted.is_empty() {
        checks.push(CheckItem {
            category: "persistence",
            name: "home_drift".into(),
            status: "ok",
            detail: "no unpersisted top-level $HOME directories detected".into(),
        });
    } else {
        checks.push(CheckItem {
            category: "persistence",
            name: "home_drift".into(),
            status: "warn",
            detail: format!(
                "{} unpersisted top-level $HOME items: {}",
                unpersisted.len(),
                unpersisted.join(", ")
            ),
        });
        for item in &unpersisted {
            suggestions.push(format!("strata persist add --user {}", item));
        }
    }

    // 4. Performance, sched_ext, I/O schedulers & CPU microarchitecture
    let uarch = detect_x86_64_uarch();
    checks.push(CheckItem {
        category: "performance",
        name: "cpu_microarch".into(),
        status: "ok",
        detail: format!("CPU supports {}", uarch),
    });

    let scx_state = fs::read_to_string("/sys/kernel/sched_ext/state")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "unavailable".into());
    let scx_ops = fs::read_to_string("/sys/kernel/sched_ext/root/ops")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "none".into());
    checks.push(CheckItem {
        category: "performance",
        name: "sched_ext".into(),
        status: "ok",
        detail: format!("sched_ext state={}, ops={}", scx_state, scx_ops),
    });

    let swaps = fs::read_to_string("/proc/swaps").unwrap_or_default();
    let has_zram = swaps.contains("zram");
    checks.push(CheckItem {
        category: "performance",
        name: "zram_swap".into(),
        status: if has_zram { "ok" } else { "warn" },
        detail: if has_zram {
            "compressed zram swap device active".into()
        } else {
            "no active zram swap device found in /proc/swaps".into()
        },
    });

    // 5. Hardware Drift Detection (GPU + Battery vs Profile)
    let live_gpus = detect_live_gpus();
    let has_battery = detect_battery();
    if let Some(doc) = &doc_opt {
        let cfg_profile = doc
            .get("profile")
            .and_then(|v| v.as_str())
            .unwrap_or("desktop");
        if has_battery && cfg_profile == "desktop" {
            checks.push(CheckItem {
                category: "hardware",
                name: "battery_profile_alignment".into(),
                status: "warn",
                detail: "Battery detected but profile is 'desktop' (consider 'laptop' for adaptive power)".into(),
            });
            suggestions.push("strata profile set laptop".into());
        } else {
            checks.push(CheckItem {
                category: "hardware",
                name: "battery_profile_alignment".into(),
                status: "ok",
                detail: format!(
                    "profile '{}' aligns with power supply (battery={})",
                    cfg_profile, has_battery
                ),
            });
        }

        let cfg_gpus: Vec<String> = doc
            .get_path(&["hardware", "gpu"])
            .or_else(|| doc.get("gpu"))
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        if !live_gpus.is_empty() && !cfg_gpus.is_empty() && live_gpus != cfg_gpus {
            checks.push(CheckItem {
                category: "hardware",
                name: "gpu_drift".into(),
                status: "warn",
                detail: format!(
                    "manifest GPUs {:?} differ from detected PCI GPUs {:?}",
                    cfg_gpus, live_gpus
                ),
            });
        } else {
            checks.push(CheckItem {
                category: "hardware",
                name: "gpu_drift".into(),
                status: "ok",
                detail: format!("detected PCI GPUs: {:?}", live_gpus),
            });
        }
    }

    // 6. Desktop & User Seed Status
    let seed_states = check_user_seeds();
    checks.push(CheckItem {
        category: "desktop",
        name: "user_seeds".into(),
        status: "ok",
        detail: format!("{} Tier-2 user seed files present", seed_states),
    });

    // Compute aggregate status
    let fail_count = checks.iter().filter(|c| c.status == "fail").count();
    let warn_count = checks.iter().filter(|c| c.status == "warn").count();
    let ok_count = checks.iter().filter(|c| c.status == "ok").count();

    if cfg.json.value {
        let items_json: Vec<JsonValue> = checks
            .iter()
            .map(|c| {
                JsonValue::Object(vec![
                    ("category".into(), JsonValue::String(c.category.into())),
                    ("name".into(), JsonValue::String(c.name.clone())),
                    ("status".into(), JsonValue::String(c.status.into())),
                    ("detail".into(), JsonValue::String(c.detail.clone())),
                ])
            })
            .collect();
        let sugg_json: Vec<JsonValue> = suggestions
            .iter()
            .map(|s| JsonValue::String(s.clone()))
            .collect();
        let out = JsonValue::Object(vec![
            (
                "summary".into(),
                JsonValue::Object(vec![
                    ("ok".into(), JsonValue::Number(ok_count as f64)),
                    ("warn".into(), JsonValue::Number(warn_count as f64)),
                    ("fail".into(), JsonValue::Number(fail_count as f64)),
                    ("healthy".into(), JsonValue::Bool(fail_count == 0)),
                ]),
            ),
            ("checks".into(), JsonValue::Array(items_json)),
            ("suggestions".into(), JsonValue::Array(sugg_json)),
            (
                "unpersisted_home".into(),
                JsonValue::Array(unpersisted.into_iter().map(JsonValue::String).collect()),
            ),
        ]);
        println!("{}", out.to_string_pretty());
    } else {
        let p = cfg.printer();
        p.header(if is_audit {
            "StrataOS Stateless & Security Drift Audit"
        } else {
            "StrataOS System Health Diagnostics (doctor)"
        });
        for c in &checks {
            let badge = match c.status {
                "ok" => p.green("[OK]  "),
                "warn" => p.yellow("[WARN]"),
                _ => p.red("[FAIL]"),
            };
            println!(
                "  {} {:<12} {:<26} {}",
                badge,
                p.dim(c.category),
                p.bold(&c.name),
                c.detail
            );
        }
        println!(
            "\n  Summary: {} passed, {} warnings, {} failed",
            p.green(&ok_count.to_string()),
            p.yellow(&warn_count.to_string()),
            p.red(&fail_count.to_string())
        );

        if show_suggest && !suggestions.is_empty() {
            p.header("Recommended Actions");
            for s in &suggestions {
                println!("  -> {}", p.cyan(s));
            }
        }
    }

    if fail_count > 0 || (strict && warn_count > 0) {
        EXIT_FAILURE
    } else {
        EXIT_OK
    }
}

fn find_mount_fstype<'a>(mounts: &'a str, target: &str) -> Option<&'a str> {
    let mut found = None;
    for line in mounts.lines() {
        let mut parts = line.split_whitespace();
        let _dev = parts.next()?;
        let mp = parts.next()?;
        let fstype = parts.next()?;
        if mp == target {
            found = Some(fstype);
        }
    }
    found
}

fn scan_unpersisted_home(doc: Option<&JsonValue>) -> Vec<String> {
    let Ok(home) = env::var("HOME") else {
        return Vec::new();
    };
    let home_path = Path::new(&home);
    if !home_path.exists() {
        return Vec::new();
    }

    let mut persisted_roots: Vec<String> = DEFAULT_PERSISTED_USER_DIRS
        .iter()
        .chain(DEFAULT_PERSISTED_USER_FILES.iter())
        .map(|s| s.split('/').next().unwrap_or(s).to_string())
        .collect();

    if let Some(d) = doc {
        for field in ["directories", "files"] {
            if let Some(arr) = d
                .get_path(&["persistence", "user", field])
                .and_then(|v| v.as_array())
            {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        if let Some(first) = s.split('/').next() {
                            persisted_roots.push(first.to_string());
                        }
                    }
                }
            }
        }
    }

    let mut drift = Vec::new();
    if let Ok(entries) = fs::read_dir(home_path) {
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            if !persisted_roots.iter().any(|r| r == &name) {
                drift.push(name);
            }
        }
    }
    drift.sort();
    drift
}

pub fn detect_x86_64_uarch() -> &'static str {
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let flags_line = cpuinfo
        .lines()
        .find(|l| l.starts_with("flags"))
        .unwrap_or("");
    let has = |f: &str| flags_line.split_whitespace().any(|tok| tok == f);

    let v2 = has("cx16") && has("lahf_lm") && has("popcnt") && has("sse4_1") && has("sse4_2") && has("ssse3");
    let v3 = v2 && has("avx") && has("avx2") && has("bmi1") && has("bmi2") && has("fma") && has("movbe");
    let v4 = v3 && has("avx512f") && has("avx512bw") && has("avx512cd") && has("avx512dq") && has("avx512vl");

    if v4 {
        "x86-64-v4"
    } else if v3 {
        "x86-64-v3"
    } else if v2 {
        "x86-64-v2"
    } else {
        "x86-64-v1"
    }
}

pub fn detect_live_gpus() -> Vec<String> {
    let mut gpus = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/bus/pci/devices") else {
        return gpus;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let class = fs::read_to_string(path.join("class")).unwrap_or_default();
        let class_trimmed = class.trim();
        // PCI class 0x0300xx (VGA) or 0x0302xx (3D controller) or 0x0380xx (Display controller)
        if !class_trimmed.starts_with("0x03") {
            continue;
        }
        let vendor = fs::read_to_string(path.join("vendor")).unwrap_or_default();
        let v_name = match vendor.trim() {
            "0x8086" => Some("intel"),
            "0x1002" => Some("amd"),
            "0x10de" => Some("nvidia"),
            _ => None,
        };
        if let Some(v) = v_name {
            if !gpus.iter().any(|x| x == v) {
                gpus.push(v.to_string());
            }
        }
    }
    gpus.sort();
    gpus
}

pub fn detect_battery() -> bool {
    let Ok(entries) = fs::read_dir("/sys/class/power_supply") else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("BAT") {
            return true;
        }
    }
    false
}

fn check_user_seeds() -> usize {
    let Ok(home) = env::var("HOME") else {
        return 0;
    };
    let hp = Path::new(&home);
    let candidates = [
        ".config/kdeglobals",
        ".config/kwinrc",
        ".config/kitty/kitty.conf",
        ".config/gtk-3.0/gtk.css",
        ".config/gtk-4.0/gtk.css",
        ".config/nvim/init.lua",
        ".config/mpv/mpv.conf",
        ".config/fastfetch/config.jsonc",
    ];
    candidates
        .iter()
        .filter(|rel| hp.join(rel).exists())
        .count()
}
