//! Transactional Declarative State Mutation Engine (`pkg`, `persist`, `feature`,
//! `profile`, `ssh`, `display`, `setup`).

use crate::config::CliConfig;
use crate::json::JsonValue;
use crate::schema::{
    is_valid_ssh_key, normalize_to_v2, validate_manifest, FEATURES, PALETTES, PROFILES,
};
use crate::term::FileLock;
use crate::{EXIT_FAILURE, EXIT_LOCKED, EXIT_OK, EXIT_USAGE};
use std::fs;
use std::path::Path;

pub fn load_manifest(path: &Path) -> Result<JsonValue, String> {
    if !path.exists() {
        return Err(format!("manifest file not found at {}", path.display()));
    }
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {}", path.display(), e))?;
    JsonValue::parse(&raw).map_err(|e| format!("invalid JSON in {}: {}", path.display(), e))
}

pub fn save_manifest_atomic(cfg: &CliConfig, doc: &JsonValue) -> Result<(), i32> {
    let p = cfg.printer();
    if let Err(errs) = validate_manifest(doc) {
        p.error("manifest validation failed:");
        for e in errs {
            eprintln!("  - {}", e);
        }
        return Err(EXIT_FAILURE);
    }

    if cfg.dry_run.value {
        if cfg.json.value {
            println!("{}", doc.to_string_pretty());
        } else {
            p.info(&format!(
                "[dry-run] Would write updated manifest to {}",
                cfg.manifest_path.value.display()
            ));
        }
        return Ok(());
    }

    let _lock = match FileLock::acquire(&cfg.lock_file.value, true) {
        Ok(l) => l,
        Err(msg) => {
            p.error(&msg);
            return Err(EXIT_LOCKED);
        }
    };

    let target = &cfg.manifest_path.value;
    if let Some(parent) = target.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if target.exists() {
        let bak = target.with_extension("json.bak");
        let _ = fs::copy(target, &bak);
    }
    let tmp = target.with_extension("json.tmp");
    let content = format!("{}\n", doc.to_string_pretty());
    if let Err(e) = fs::write(&tmp, content) {
        p.error(&format!("failed to write {}: {}", tmp.display(), e));
        return Err(EXIT_FAILURE);
    }
    if let Err(e) = fs::rename(&tmp, target) {
        p.error(&format!(
            "failed to rename {} -> {}: {}",
            tmp.display(),
            target.display(),
            e
        ));
        return Err(EXIT_FAILURE);
    }
    Ok(())
}

// ── `strata pkg` ────────────────────────────────────────────────────────────

pub fn cmd_pkg(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let mut doc = match load_manifest(&cfg.manifest_path.value) {
        Ok(d) => d,
        Err(e) => {
            p.error(&e);
            return EXIT_FAILURE;
        }
    };

    match sub {
        "list" => {
            let pkgs = doc
                .get("extraPackages")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            if cfg.json.value {
                println!("{}", JsonValue::Array(pkgs).to_string_pretty());
            } else {
                p.header("Declarative Extra Packages (manifest.json)");
                if pkgs.is_empty() {
                    println!("  (none)");
                } else {
                    for item in pkgs {
                        if let Some(s) = item.as_str() {
                            println!("  - {}", s);
                        }
                    }
                }
            }
            EXIT_OK
        }
        "add" => {
            let to_add: Vec<&String> = args
                .iter()
                .skip(1)
                .filter(|a| !a.starts_with('-'))
                .collect();
            if to_add.is_empty() {
                p.error("usage: strata pkg add <pkg...>");
                return EXIT_USAGE;
            }
            let mut list: Vec<String> = doc
                .get("extraPackages")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();

            for pkg in &to_add {
                if !list.contains(pkg) {
                    list.push((*pkg).clone());
                }
            }
            let json_arr = JsonValue::Array(list.into_iter().map(JsonValue::String).collect());
            doc.set("extraPackages", json_arr);
            if let Err(rc) = save_manifest_atomic(cfg, &doc) {
                return rc;
            }
            p.ok(&format!(
                "Added package(s): {}",
                to_add
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            EXIT_OK
        }
        "remove" | "rm" => {
            let to_rm: Vec<&String> = args
                .iter()
                .skip(1)
                .filter(|a| !a.starts_with('-'))
                .collect();
            if to_rm.is_empty() {
                p.error("usage: strata pkg remove <pkg...>");
                return EXIT_USAGE;
            }
            let list: Vec<String> = doc
                .get("extraPackages")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .filter(|s| !to_rm.contains(&s))
                        .collect()
                })
                .unwrap_or_default();
            let json_arr = JsonValue::Array(list.into_iter().map(JsonValue::String).collect());
            doc.set("extraPackages", json_arr);
            if let Err(rc) = save_manifest_atomic(cfg, &doc) {
                return rc;
            }
            p.ok(&format!(
                "Removed package(s): {}",
                to_rm
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            EXIT_OK
        }
        _ => {
            p.error(&format!(
                "unknown pkg subcommand '{}'. Expected: list, add, remove",
                sub
            ));
            EXIT_USAGE
        }
    }
}

// ── `strata persist` ────────────────────────────────────────────────────────

pub fn cmd_persist(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let sub = args.first().map(|s| s.as_str()).unwrap_or("status");
    let mut doc = match load_manifest(&cfg.manifest_path.value) {
        Ok(d) => d,
        Err(e) => {
            p.error(&e);
            return EXIT_FAILURE;
        }
    };

    match sub {
        "list" | "status" => {
            let preset = doc
                .get_path(&["persistence", "preset"])
                .and_then(|v| v.as_str())
                .unwrap_or("workstation")
                .to_string();
            let sys_dirs = doc
                .get_path(&["persistence", "directories"])
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let sys_files = doc
                .get_path(&["persistence", "files"])
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let usr_dirs = doc
                .get_path(&["persistence", "user", "directories"])
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let usr_files = doc
                .get_path(&["persistence", "user", "files"])
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();

            if cfg.json.value {
                let out = JsonValue::Object(vec![
                    ("preset".into(), JsonValue::String(preset)),
                    (
                        "persist_root".into(),
                        JsonValue::String(cfg.persist_root.value.display().to_string()),
                    ),
                    ("system_directories".into(), JsonValue::Array(sys_dirs)),
                    ("system_files".into(), JsonValue::Array(sys_files)),
                    ("user_directories".into(), JsonValue::Array(usr_dirs)),
                    ("user_files".into(), JsonValue::Array(usr_files)),
                ]);
                println!("{}", out.to_string_pretty());
            } else {
                p.header("StrataOS Selective Persistence Configuration");
                println!("  {:<18} {}", p.bold("Preset:"), preset);
                println!(
                    "  {:<18} {}",
                    p.bold("Persist Root:"),
                    cfg.persist_root.value.display()
                );
                println!("  {:<18} {} extra", p.bold("System Dirs:"), sys_dirs.len());
                for d in &sys_dirs {
                    if let Some(s) = d.as_str() {
                        println!("    - {}", s);
                    }
                }
                println!("  {:<18} {} extra", p.bold("System Files:"), sys_files.len());
                for f in &sys_files {
                    if let Some(s) = f.as_str() {
                        println!("    - {}", s);
                    }
                }
                println!("  {:<18} {} extra", p.bold("User Dirs:"), usr_dirs.len());
                for d in &usr_dirs {
                    if let Some(s) = d.as_str() {
                        println!("    - ~/{}", s);
                    }
                }
                println!("  {:<18} {} extra", p.bold("User Files:"), usr_files.len());
                for f in &usr_files {
                    if let Some(s) = f.as_str() {
                        println!("    - ~/{}", s);
                    }
                }
            }
            EXIT_OK
        }
        "add" | "remove" | "rm" => {
            let is_add = sub == "add";
            let mut is_system = false;
            let mut is_user = false;
            let mut is_file = false;
            let mut target_path: Option<String> = None;

            for a in args.iter().skip(1) {
                match a.as_str() {
                    "--system" => is_system = true,
                    "--user" => is_user = true,
                    "--file" => is_file = true,
                    "--dir" | "--directory" => is_file = false,
                    s if !s.starts_with('-') => target_path = Some(s.to_string()),
                    _ => {}
                }
            }

            let Some(raw_path) = target_path else {
                p.error(&format!(
                    "usage: strata persist {} [--system|--user] [--file] <path>",
                    sub
                ));
                return EXIT_USAGE;
            };

            let system_scope = if is_system {
                true
            } else if is_user {
                false
            } else {
                raw_path.starts_with('/')
            };

            let key_path: Vec<&str> = match (system_scope, is_file) {
                (true, false) => vec!["persistence", "directories"],
                (true, true) => vec!["persistence", "files"],
                (false, false) => vec!["persistence", "user", "directories"],
                (false, true) => vec!["persistence", "user", "files"],
            };

            let mut list: Vec<String> = doc
                .get_path(&key_path)
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();

            if is_add {
                if !list.contains(&raw_path) {
                    list.push(raw_path.clone());
                }
            } else {
                list.retain(|x| x != &raw_path);
            }

            doc.set_path(
                &key_path,
                JsonValue::Array(list.into_iter().map(JsonValue::String).collect()),
            );

            if let Err(rc) = save_manifest_atomic(cfg, &doc) {
                return rc;
            }
            p.ok(&format!(
                "{} persistent {} '{}'",
                if is_add { "Added" } else { "Removed" },
                if is_file { "file" } else { "directory" },
                raw_path
            ));
            EXIT_OK
        }
        _ => {
            p.error(&format!(
                "unknown persist subcommand '{}'. Expected: status, list, add, remove",
                sub
            ));
            EXIT_USAGE
        }
    }
}

// ── `strata feature` ────────────────────────────────────────────────────────

pub fn cmd_feature(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let mut doc = match load_manifest(&cfg.manifest_path.value) {
        Ok(d) => d,
        Err(e) => {
            p.error(&e);
            return EXIT_FAILURE;
        }
    };

    match sub {
        "list" => {
            let mut items = Vec::new();
            for &feat in FEATURES {
                let enabled = doc
                    .get_path(&["features", feat])
                    .and_then(|v| v.as_bool())
                    .or_else(|| doc.get(feat).and_then(|v| v.as_bool()))
                    .unwrap_or(matches!(feat, "flatpak" | "bluetooth" | "shell"));
                items.push((feat.to_string(), JsonValue::Bool(enabled)));
            }
            let obj = JsonValue::Object(items.clone());
            if cfg.json.value {
                println!("{}", obj.to_string_pretty());
            } else {
                p.header("StrataOS Subsystem Features");
                for (k, v) in items {
                    let b = v.as_bool().unwrap_or(false);
                    let status = if b {
                        p.green("enabled")
                    } else {
                        p.dim("disabled")
                    };
                    println!("  {:<15} {}", p.bold(&k), status);
                }
            }
            EXIT_OK
        }
        "enable" | "disable" => {
            let Some(name) = args.get(1).map(|s| s.as_str()) else {
                p.error(&format!(
                    "usage: strata feature {} <{}>",
                    sub,
                    FEATURES.join("|")
                ));
                return EXIT_USAGE;
            };
            if !FEATURES.contains(&name) {
                p.error(&format!(
                    "unknown feature '{}'. Valid features: {}",
                    name,
                    FEATURES.join(", ")
                ));
                return EXIT_USAGE;
            }
            let enable = sub == "enable";
            doc.set_path(&["features", name], JsonValue::Bool(enable));
            if let Err(rc) = save_manifest_atomic(cfg, &doc) {
                return rc;
            }
            p.ok(&format!(
                "Feature '{}' {}",
                name,
                if enable { "enabled" } else { "disabled" }
            ));
            EXIT_OK
        }
        _ => {
            p.error(&format!(
                "unknown feature subcommand '{}'. Expected: list, enable, disable",
                sub
            ));
            EXIT_USAGE
        }
    }
}

// ── `strata profile` ────────────────────────────────────────────────────────

pub fn cmd_profile(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let sub = args.first().map(|s| s.as_str()).unwrap_or("show");
    let mut doc = match load_manifest(&cfg.manifest_path.value) {
        Ok(d) => d,
        Err(e) => {
            p.error(&e);
            return EXIT_FAILURE;
        }
    };

    match sub {
        "show" | "list" => {
            let active = doc
                .get("profile")
                .and_then(|v| v.as_str())
                .unwrap_or("desktop")
                .to_string();
            if cfg.json.value {
                let out = JsonValue::Object(vec![
                    ("active".into(), JsonValue::String(active)),
                    (
                        "available".into(),
                        JsonValue::Array(
                            PROFILES
                                .iter()
                                .map(|s| JsonValue::String((*s).to_string()))
                                .collect(),
                        ),
                    ),
                ]);
                println!("{}", out.to_string_pretty());
            } else {
                p.header("StrataOS Hardware-Aware System Profiles");
                for &prof in PROFILES {
                    let marker = if prof == active {
                        p.green("* (active)")
                    } else {
                        String::new()
                    };
                    println!("  {:<15} {}", p.bold(prof), marker);
                }
            }
            EXIT_OK
        }
        "set" => {
            let Some(target) = args.get(1).map(|s| s.as_str()) else {
                p.error(&format!(
                    "usage: strata profile set <{}>",
                    PROFILES.join("|")
                ));
                return EXIT_USAGE;
            };
            if !PROFILES.contains(&target) {
                p.error(&format!(
                    "invalid profile '{}'. Expected one of: {}",
                    target,
                    PROFILES.join(", ")
                ));
                return EXIT_USAGE;
            }
            doc.set("profile", JsonValue::String(target.to_string()));
            if let Err(rc) = save_manifest_atomic(cfg, &doc) {
                return rc;
            }
            p.ok(&format!("System profile set to '{}'", target));
            EXIT_OK
        }
        _ => {
            p.error(&format!(
                "unknown profile subcommand '{}'. Expected: show, set",
                sub
            ));
            EXIT_USAGE
        }
    }
}

// ── `strata ssh` ────────────────────────────────────────────────────────────

pub fn cmd_ssh(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let mut doc = match load_manifest(&cfg.manifest_path.value) {
        Ok(d) => d,
        Err(e) => {
            p.error(&e);
            return EXIT_FAILURE;
        }
    };

    match sub {
        "list" | "status" => {
            let enabled = doc
                .get_path(&["security", "ssh", "enable"])
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let pw_auth = doc
                .get_path(&["security", "ssh", "passwordAuthentication"])
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let keys = doc
                .get_path(&["security", "ssh", "authorizedKeys"])
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();

            if cfg.json.value {
                let out = JsonValue::Object(vec![
                    ("enable".into(), JsonValue::Bool(enabled)),
                    ("passwordAuthentication".into(), JsonValue::Bool(pw_auth)),
                    ("authorizedKeys".into(), JsonValue::Array(keys)),
                ]);
                println!("{}", out.to_string_pretty());
            } else {
                p.header("OpenSSH Declarative Security Configuration");
                println!("  {:<24} {}", p.bold("Enabled:"), enabled);
                println!("  {:<24} {}", p.bold("Password Auth:"), pw_auth);
                println!("  {:<24} {}", p.bold("Authorized Keys:"), keys.len());
                for k in keys {
                    if let Some(s) = k.as_str() {
                        println!("    - {}", s);
                    }
                }
            }
            EXIT_OK
        }
        "enable" | "disable" => {
            let enable = sub == "enable";
            doc.set_path(&["security", "ssh", "enable"], JsonValue::Bool(enable));
            if let Err(rc) = save_manifest_atomic(cfg, &doc) {
                return rc;
            }
            p.ok(&format!(
                "OpenSSH server {}",
                if enable { "enabled" } else { "disabled" }
            ));
            EXIT_OK
        }
        "add-key" => {
            let Some(key) = args.get(1) else {
                p.error("usage: strata ssh add-key \"<ssh-ed25519 AAAA...>\"");
                return EXIT_USAGE;
            };
            if !is_valid_ssh_key(key) {
                p.error("invalid OpenSSH public key format");
                return EXIT_FAILURE;
            }
            let mut keys: Vec<String> = doc
                .get_path(&["security", "ssh", "authorizedKeys"])
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            if !keys.contains(key) {
                keys.push(key.clone());
            }
            doc.set_path(
                &["security", "ssh", "authorizedKeys"],
                JsonValue::Array(keys.into_iter().map(JsonValue::String).collect()),
            );
            if let Err(rc) = save_manifest_atomic(cfg, &doc) {
                return rc;
            }
            p.ok("Added SSH authorized public key");
            EXIT_OK
        }
        "remove-key" => {
            let Some(pattern) = args.get(1) else {
                p.error("usage: strata ssh remove-key \"<key-or-substring>\"");
                return EXIT_USAGE;
            };
            let keys: Vec<String> = doc
                .get_path(&["security", "ssh", "authorizedKeys"])
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .filter(|k| !k.contains(pattern.as_str()))
                        .collect()
                })
                .unwrap_or_default();
            doc.set_path(
                &["security", "ssh", "authorizedKeys"],
                JsonValue::Array(keys.into_iter().map(JsonValue::String).collect()),
            );
            if let Err(rc) = save_manifest_atomic(cfg, &doc) {
                return rc;
            }
            p.ok("Removed matching SSH authorized key(s)");
            EXIT_OK
        }
        _ => {
            p.error(&format!(
                "unknown ssh subcommand '{}'. Expected: list, enable, disable, add-key, remove-key",
                sub
            ));
            EXIT_USAGE
        }
    }
}

// ── `strata display` ────────────────────────────────────────────────────────

pub fn cmd_display(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let mut doc = match load_manifest(&cfg.manifest_path.value) {
        Ok(d) => d,
        Err(e) => {
            p.error(&e);
            return EXIT_FAILURE;
        }
    };

    match sub {
        "list" => {
            let monitors = doc
                .get_path(&["desktop", "monitors"])
                .or_else(|| doc.get("monitors"))
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            if cfg.json.value {
                println!("{}", JsonValue::Array(monitors).to_string_pretty());
            } else {
                p.header("Declarative Monitor Topology (strata.desktop.monitors)");
                if monitors.is_empty() {
                    println!("  (auto-configured by KWin Wayland with automatic VRR)");
                } else {
                    for m in monitors {
                        let out = m.get("output").and_then(|v| v.as_str()).unwrap_or("?");
                        let mode = m
                            .get("mode")
                            .and_then(|v| v.as_str())
                            .unwrap_or("preferred");
                        let scale = m.get("scale").and_then(|v| v.as_str()).unwrap_or("1");
                        let vrr = m.get("vrr").and_then(|v| v.as_str()).unwrap_or("automatic");
                        println!(
                            "  - {:<12} mode={} scale={} vrr={}",
                            p.bold(out),
                            mode,
                            scale,
                            vrr
                        );
                    }
                }
            }
            EXIT_OK
        }
        "set-monitor" => {
            let Some(output_name) = args.get(1).filter(|s| !s.starts_with('-')) else {
                p.error("usage: strata display set-monitor <OUTPUT> [--mode M] [--pos X,Y] [--scale S] [--vrr automatic|always|never] [--rotation normal|left|right|inverted]");
                return EXIT_USAGE;
            };
            let mut mode = "preferred".to_string();
            let mut pos = "auto".to_string();
            let mut scale = "1".to_string();
            let mut vrr = "automatic".to_string();
            let mut rotation = "normal".to_string();

            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--mode" if i + 1 < args.len() => {
                        mode = args[i + 1].clone();
                        i += 2;
                    }
                    "--pos" | "--position" if i + 1 < args.len() => {
                        pos = args[i + 1].clone();
                        i += 2;
                    }
                    "--scale" if i + 1 < args.len() => {
                        scale = args[i + 1].clone();
                        i += 2;
                    }
                    "--vrr" if i + 1 < args.len() => {
                        vrr = args[i + 1].clone();
                        i += 2;
                    }
                    "--rotation" if i + 1 < args.len() => {
                        rotation = args[i + 1].clone();
                        i += 2;
                    }
                    _ => i += 1,
                }
            }

            let entry = JsonValue::Object(vec![
                ("output".into(), JsonValue::String(output_name.clone())),
                ("mode".into(), JsonValue::String(mode)),
                ("position".into(), JsonValue::String(pos)),
                ("scale".into(), JsonValue::String(scale)),
                ("vrr".into(), JsonValue::String(vrr)),
                ("rotation".into(), JsonValue::String(rotation)),
            ]);

            let mut monitors: Vec<JsonValue> = doc
                .get_path(&["desktop", "monitors"])
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            monitors.retain(|m| {
                m.get("output").and_then(|v| v.as_str()) != Some(output_name.as_str())
            });
            monitors.push(entry);

            doc.set_path(&["desktop", "monitors"], JsonValue::Array(monitors));
            if let Err(rc) = save_manifest_atomic(cfg, &doc) {
                return rc;
            }
            p.ok(&format!(
                "Configured declarative monitor output '{}'",
                output_name
            ));
            EXIT_OK
        }
        "clear-monitors" => {
            doc.set_path(&["desktop", "monitors"], JsonValue::Array(Vec::new()));
            if let Err(rc) = save_manifest_atomic(cfg, &doc) {
                return rc;
            }
            p.ok("Cleared declarative monitor overrides");
            EXIT_OK
        }
        _ => {
            p.error(&format!(
                "unknown display subcommand '{}'. Expected: list, set-monitor, clear-monitors",
                sub
            ));
            EXIT_USAGE
        }
    }
}

// ── `strata setup` ──────────────────────────────────────────────────────────

pub fn cmd_setup(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let mut from_json: Option<String> = None;
    let mut hostname: Option<String> = None;
    let mut username: Option<String> = None;
    let mut profile: Option<String> = None;
    let mut palette: Option<String> = None;
    let mut disk: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--from-json" if i + 1 < args.len() => {
                from_json = Some(args[i + 1].clone());
                i += 2;
            }
            "--hostname" if i + 1 < args.len() => {
                hostname = Some(args[i + 1].clone());
                i += 2;
            }
            "--username" if i + 1 < args.len() => {
                username = Some(args[i + 1].clone());
                i += 2;
            }
            "--profile" if i + 1 < args.len() => {
                profile = Some(args[i + 1].clone());
                i += 2;
            }
            "--palette" | "--theme" if i + 1 < args.len() => {
                palette = Some(args[i + 1].clone());
                i += 2;
            }
            "--disk" if i + 1 < args.len() => {
                disk = Some(args[i + 1].clone());
                i += 2;
            }
            _ => i += 1,
        }
    }

    let base_doc = if let Some(src_path) = from_json {
        match load_manifest(Path::new(&src_path)) {
            Ok(d) => normalize_to_v2(&d),
            Err(e) => {
                p.error(&e);
                return EXIT_FAILURE;
            }
        }
    } else if cfg.manifest_path.value.exists() {
        match load_manifest(&cfg.manifest_path.value) {
            Ok(d) => normalize_to_v2(&d),
            Err(e) => {
                p.error(&e);
                return EXIT_FAILURE;
            }
        }
    } else {
        let example = include_str!("../../../manifest.example.json");
        JsonValue::parse(example).unwrap_or_else(|_| JsonValue::Object(Vec::new()))
    };

    let mut doc = base_doc;
    if let Some(h) = hostname {
        doc.set("hostname", JsonValue::String(h));
    }
    if let Some(u) = username {
        doc.set("username", JsonValue::String(u));
    }
    if let Some(pr) = profile {
        if !PROFILES.contains(&pr.as_str()) {
            p.error(&format!(
                "invalid profile '{}'. Expected one of: {}",
                pr,
                PROFILES.join(", ")
            ));
            return EXIT_USAGE;
        }
        doc.set("profile", JsonValue::String(pr));
    }
    if let Some(pal) = palette {
        if !PALETTES.contains(&pal.as_str()) {
            p.error(&format!(
                "invalid palette '{}'. Expected one of: {}",
                pal,
                PALETTES.join(", ")
            ));
            return EXIT_USAGE;
        }
        doc.set_path(&["theme", "palette"], JsonValue::String(pal));
    }
    if let Some(d) = disk {
        doc.set_path(&["storage", "disk"], JsonValue::String(d));
    }

    if let Err(rc) = save_manifest_atomic(cfg, &doc) {
        return rc;
    }
    p.ok(&format!(
        "Configured StrataOS manifest at {}",
        cfg.manifest_path.value.display()
    ));
    EXIT_OK
}
