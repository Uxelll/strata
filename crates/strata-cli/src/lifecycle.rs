//! System Lifecycle Engine: Single-Build `rebuild`, `boot`, `update`, `rollback`,
//! `clean`, `passwd`, `settings`, and `status`.

use crate::config::CliConfig;
use crate::json::JsonValue;
use crate::schema::validate_manifest;
use crate::snapshot::list_snapshots;
use crate::state::{load_manifest, save_manifest_atomic};
use crate::term::{confirm, is_root, FileLock};
use crate::{EXIT_CANCELLED, EXIT_FAILURE, EXIT_LOCKED, EXIT_OK, EXIT_USAGE, VERSION};
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn cmd_status(cfg: &CliConfig) -> i32 {
    let p = cfg.printer();
    let doc_res = load_manifest(&cfg.manifest_path.value);
    let valid = doc_res
        .as_ref()
        .map(|d| validate_manifest(d).is_ok())
        .unwrap_or(false);

    let hostname = doc_res
        .as_ref()
        .ok()
        .and_then(|d| d.get("hostname").and_then(|v| v.as_str()))
        .unwrap_or("strata")
        .to_string();
    let profile = doc_res
        .as_ref()
        .ok()
        .and_then(|d| d.get("profile").and_then(|v| v.as_str()))
        .unwrap_or("desktop")
        .to_string();
    let palette = doc_res
        .as_ref()
        .ok()
        .and_then(|d| d.get_path(&["theme", "palette"]).and_then(|v| v.as_str()))
        .unwrap_or("obsidian-cyan")
        .to_string();
    let kernel = doc_res
        .as_ref()
        .ok()
        .and_then(|d| {
            d.get_path(&["hardware", "kernel"])
                .or_else(|| d.get("kernel"))
                .and_then(|v| v.as_str())
        })
        .unwrap_or("latest")
        .to_string();
    let preset = doc_res
        .as_ref()
        .ok()
        .and_then(|d| d.get_path(&["persistence", "preset"]).and_then(|v| v.as_str()))
        .unwrap_or("workstation")
        .to_string();

    let snaps = list_snapshots(cfg);
    let current_gen = fs::read_link("/nix/var/nix/profiles/system")
        .ok()
        .and_then(|pb| pb.file_name().and_then(|s| s.to_str()).map(|s| s.to_string()))
        .unwrap_or_else(|| "unknown".into());

    if cfg.json.value {
        let out = JsonValue::Object(vec![
            ("distro".into(), JsonValue::String("StrataOS".into())),
            ("version".into(), JsonValue::String(VERSION.into())),
            ("hostname".into(), JsonValue::String(hostname)),
            ("profile".into(), JsonValue::String(profile)),
            ("palette".into(), JsonValue::String(palette)),
            ("kernel_track".into(), JsonValue::String(kernel)),
            ("persistence_preset".into(), JsonValue::String(preset)),
            ("current_generation".into(), JsonValue::String(current_gen)),
            (
                "snapshot_count".into(),
                JsonValue::Number(snaps.len() as f64),
            ),
            ("manifest_valid".into(), JsonValue::Bool(valid)),
        ]);
        println!("{}", out.to_string_pretty());
        return if valid { EXIT_OK } else { EXIT_FAILURE };
    }

    p.header("StrataOS System Status");
    println!("  {:<20} StrataOS {}", p.bold("Distribution:"), VERSION);
    println!("  {:<20} {}", p.bold("Hostname:"), hostname);
    println!("  {:<20} {}", p.bold("Profile:"), profile);
    println!("  {:<20} {}", p.bold("Design Palette:"), palette);
    println!("  {:<20} {}", p.bold("Kernel Track:"), kernel);
    println!("  {:<20} {}", p.bold("Persistence Tier:"), preset);
    println!("  {:<20} {}", p.bold("Generation:"), current_gen);
    println!("  {:<20} {}", p.bold("Btrfs Snapshots:"), snaps.len());
    println!(
        "  {:<20} {}",
        p.bold("Manifest Status:"),
        if valid {
            p.green("valid (Schema v2)")
        } else {
            p.red("invalid or missing")
        }
    );
    if valid {
        EXIT_OK
    } else {
        EXIT_FAILURE
    }
}

pub fn cmd_rebuild(cfg: &CliConfig, args: &[String], boot_only: bool) -> i32 {
    let p = cfg.printer();
    let mut ask = false;
    let mut is_boot = boot_only;
    let mut passthrough: Vec<String> = Vec::new();
    let mut after_sep = false;

    for a in args {
        if after_sep {
            passthrough.push(a.clone());
            continue;
        }
        match a.as_str() {
            "--" => after_sep = true,
            "--ask" => ask = true,
            "--boot" => is_boot = true,
            other => passthrough.push(other.to_string()),
        }
    }

    // 1. Validate manifest before invoking Nix
    let doc = match load_manifest(&cfg.manifest_path.value) {
        Ok(d) => d,
        Err(e) => {
            p.error(&e);
            return EXIT_FAILURE;
        }
    };
    if let Err(errs) = validate_manifest(&doc) {
        p.error("manifest validation failed before rebuild:");
        for e in errs {
            eprintln!("  - {}", e);
        }
        return EXIT_FAILURE;
    }

    let action = if is_boot { "boot" } else { "switch" };
    let flake_ref = format!("{}#strata", cfg.flake_dir.value.display());

    if cfg.dry_run.value {
        if cfg.json.value {
            let out = JsonValue::Object(vec![
                ("action".into(), JsonValue::String(action.into())),
                ("flake".into(), JsonValue::String(flake_ref)),
                ("ask".into(), JsonValue::Bool(ask)),
                ("dry_run".into(), JsonValue::Bool(true)),
                (
                    "passthrough".into(),
                    JsonValue::Array(passthrough.into_iter().map(JsonValue::String).collect()),
                ),
            ]);
            println!("{}", out.to_string_pretty());
        } else {
            p.info(&format!(
                "[dry-run] Would run nixos-rebuild {} --flake {} {}",
                action,
                flake_ref,
                passthrough.join(" ")
            ));
        }
        return EXIT_OK;
    }

    let _lock = match FileLock::acquire(&cfg.lock_file.value, true) {
        Ok(l) => l,
        Err(msg) => {
            p.error(&msg);
            return EXIT_LOCKED;
        }
    };

    if ask {
        // Single-build preview: build once into a temp link, show closure diff, then activate directly.
        let out_link = env::temp_dir().join(format!("strata-build-{}", std::process::id()));
        let build_attr = format!(
            "{}#nixosConfigurations.strata.config.system.build.toplevel",
            cfg.flake_dir.value.display()
        );
        p.info(&format!("Building system closure {} ...", build_attr));
        let st = Command::new("nix")
            .args(["build", &build_attr, "--out-link"])
            .arg(&out_link)
            .args(&passthrough)
            .status();
        match st {
            Ok(s) if s.success() => {}
            _ => {
                p.error("nix build failed");
                return EXIT_FAILURE;
            }
        }

        if Path::new("/run/current-system").exists() {
            p.header("Closure Diff (/run/current-system -> candidate)");
            let _ = Command::new("nix")
                .args(["store", "diff-closures", "/run/current-system"])
                .arg(&out_link)
                .status();
        }

        if !confirm(
            &format!("Activate new system generation ({})?", action),
            false,
            cfg.yes.value,
        ) {
            let _ = fs::remove_file(&out_link);
            p.warn("Activation cancelled.");
            return EXIT_CANCELLED;
        }

        let target_store_path = fs::read_link(&out_link).unwrap_or_else(|_| out_link.clone());
        let switch_bin = target_store_path.join("bin/switch-to-configuration");

        let mut set_cmd = if is_root() {
            Command::new("nix-env")
        } else {
            let mut c = Command::new("sudo");
            c.arg("nix-env");
            c
        };
        let _ = set_cmd
            .args(["-p", "/nix/var/nix/profiles/system", "--set"])
            .arg(&target_store_path)
            .status();

        let mut act_cmd = if is_root() {
            Command::new(&switch_bin)
        } else {
            let mut c = Command::new("sudo");
            c.arg(&switch_bin);
            c
        };
        let act_status = act_cmd.arg(action).status();
        let _ = fs::remove_file(&out_link);
        match act_status {
            Ok(s) if s.success() => {
                p.ok(&format!("System generation activated ({})", action));
                EXIT_OK
            }
            _ => {
                p.error("failed to activate built configuration");
                EXIT_FAILURE
            }
        }
    } else {
        let mut cmd = if is_root() {
            Command::new("nixos-rebuild")
        } else {
            let mut c = Command::new("sudo");
            c.arg("nixos-rebuild");
            c
        };
        cmd.args([action, "--flake", &flake_ref]).args(&passthrough);
        match cmd.status() {
            Ok(s) if s.success() => {
                p.ok(&format!("nixos-rebuild {} completed", action));
                EXIT_OK
            }
            _ => {
                p.error(&format!("nixos-rebuild {} failed", action));
                EXIT_FAILURE
            }
        }
    }
}

pub fn cmd_update(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let do_commit = args.iter().any(|a| a == "--commit");
    let do_rebuild = args.iter().any(|a| a == "--rebuild");

    let lock_path = cfg.flake_dir.value.join("flake.lock");
    if cfg.dry_run.value {
        p.info(&format!(
            "[dry-run] Would update flake inputs in {} (commit={}, rebuild={})",
            cfg.flake_dir.value.display(),
            do_commit,
            do_rebuild
        ));
        return EXIT_OK;
    }

    let _lock = match FileLock::acquire(&cfg.lock_file.value, true) {
        Ok(l) => l,
        Err(msg) => {
            p.error(&msg);
            return EXIT_LOCKED;
        }
    };

    let before_raw = fs::read_to_string(&lock_path).unwrap_or_default();
    if lock_path.exists() {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let bak_name = format!("flake.lock.bak-{}", ts);
        let _ = fs::copy(&lock_path, cfg.flake_dir.value.join(bak_name));
        prune_lock_backups(&cfg.flake_dir.value, 5);
    }

    let st = Command::new("nix")
        .args(["flake", "update", "--flake"])
        .arg(&cfg.flake_dir.value)
        .status();
    match st {
        Ok(s) if s.success() => {}
        _ => {
            p.error("nix flake update failed");
            return EXIT_FAILURE;
        }
    }

    let after_raw = fs::read_to_string(&lock_path).unwrap_or_default();
    print_lock_diff(cfg, &before_raw, &after_raw);

    if do_commit {
        let _ = Command::new("git")
            .arg("-C")
            .arg(&cfg.flake_dir.value)
            .args(["add", "flake.lock"])
            .status();
        let _ = Command::new("git")
            .arg("-C")
            .arg(&cfg.flake_dir.value)
            .args(["commit", "-m", "chore(flake): update flake.lock"])
            .status();
    }

    if do_rebuild {
        return cmd_rebuild(cfg, &[], false);
    }
    p.ok("Flake lockfile updated.");
    EXIT_OK
}

pub fn prune_lock_backups(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut backups: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.starts_with("flake.lock.bak-"))
        .collect();
    backups.sort();
    if backups.len() > keep {
        for old in &backups[..backups.len() - keep] {
            let _ = fs::remove_file(dir.join(old));
        }
    }
}

fn print_lock_diff(cfg: &CliConfig, before: &str, after: &str) {
    let p = cfg.printer();
    let Ok(b_json) = JsonValue::parse(before) else {
        return;
    };
    let Ok(a_json) = JsonValue::parse(after) else {
        return;
    };
    let Some(b_nodes) = b_json.get("nodes").and_then(|v| v.as_object()) else {
        return;
    };
    let Some(a_nodes) = a_json.get("nodes").and_then(|v| v.as_object()) else {
        return;
    };

    p.header("Flake Input Changes");
    let mut changed = 0usize;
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
            let b_short = &b_rev[..b_rev.len().min(9)];
            let a_short = &a_rev[..a_rev.len().min(9)];
            println!("  {:<15} {} -> {}", p.bold(name), b_short, a_short);
            changed += 1;
        }
    }
    if changed == 0 {
        println!("  (all flake inputs already up-to-date)");
    }
}

pub fn cmd_rollback(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let mut target_gen: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        if (args[i] == "--generation" || args[i] == "-g") && i + 1 < args.len() {
            target_gen = Some(args[i + 1].clone());
            i += 2;
        } else if !args[i].starts_with('-') {
            target_gen = Some(args[i].clone());
            i += 1;
        } else {
            i += 1;
        }
    }

    if cfg.dry_run.value {
        match target_gen {
            Some(g) => p.info(&format!("[dry-run] Would rollback to generation {}", g)),
            None => p.info("[dry-run] Would rollback to previous generation"),
        }
        return EXIT_OK;
    }

    let _lock = match FileLock::acquire(&cfg.lock_file.value, true) {
        Ok(l) => l,
        Err(msg) => {
            p.error(&msg);
            return EXIT_LOCKED;
        }
    };

    if let Some(gen_id) = target_gen {
        if !gen_id.bytes().all(|b| b.is_ascii_digit()) {
            p.error("generation number must be a positive integer");
            return EXIT_USAGE;
        }
        let mut sw = if is_root() {
            Command::new("nix-env")
        } else {
            let mut c = Command::new("sudo");
            c.arg("nix-env");
            c
        };
        let st = sw
            .args([
                "-p",
                "/nix/var/nix/profiles/system",
                "--switch-generation",
                &gen_id,
            ])
            .status();
        if !st.map(|s| s.success()).unwrap_or(false) {
            p.error(&format!("failed to switch to generation {}", gen_id));
            return EXIT_FAILURE;
        }
        let mut act = if is_root() {
            Command::new("/nix/var/nix/profiles/system/bin/switch-to-configuration")
        } else {
            let mut c = Command::new("sudo");
            c.arg("/nix/var/nix/profiles/system/bin/switch-to-configuration");
            c
        };
        match act.arg("switch").status() {
            Ok(s) if s.success() => {
                p.ok(&format!("Rolled back to system generation {}", gen_id));
                EXIT_OK
            }
            _ => {
                p.error("failed to activate selected generation");
                EXIT_FAILURE
            }
        }
    } else {
        let mut cmd = if is_root() {
            Command::new("nixos-rebuild")
        } else {
            let mut c = Command::new("sudo");
            c.arg("nixos-rebuild");
            c
        };
        match cmd.args(["switch", "--rollback"]).status() {
            Ok(s) if s.success() => {
                p.ok("Rolled back to previous system generation");
                EXIT_OK
            }
            _ => {
                p.error("rollback failed");
                EXIT_FAILURE
            }
        }
    }
}

pub fn cmd_clean(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let mut keep_n: Option<usize> = None;
    let mut keep_since: Option<String> = None;
    let mut do_optimise = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--keep" if i + 1 < args.len() => {
                let Ok(n) = args[i + 1].parse::<usize>() else {
                    p.error("--keep requires a positive integer");
                    return EXIT_USAGE;
                };
                if n == 0 {
                    p.error("--keep must be >= 1");
                    return EXIT_USAGE;
                }
                keep_n = Some(n);
                i += 2;
            }
            "--keep-since" if i + 1 < args.len() => {
                keep_since = Some(args[i + 1].clone());
                i += 2;
            }
            "--optimise" | "--optimize" => {
                do_optimise = true;
                i += 1;
            }
            _ => i += 1,
        }
    }

    if keep_n.is_some() && keep_since.is_some() {
        p.error("--keep and --keep-since are mutually exclusive");
        return EXIT_USAGE;
    }

    let delete_arg = if let Some(n) = keep_n {
        format!("+{}", n)
    } else if let Some(s) = keep_since {
        s
    } else {
        "14d".to_string()
    };

    if cfg.dry_run.value {
        p.info(&format!(
            "[dry-run] Would delete system generations matching '{}' (preserving current generation) and run nix-collect-garbage{}",
            delete_arg,
            if do_optimise { " + nix store optimise" } else { "" }
        ));
        return EXIT_OK;
    }

    let _lock = match FileLock::acquire(&cfg.lock_file.value, true) {
        Ok(l) => l,
        Err(msg) => {
            p.error(&msg);
            return EXIT_LOCKED;
        }
    };

    let mut env_cmd = if is_root() {
        Command::new("nix-env")
    } else {
        let mut c = Command::new("sudo");
        c.arg("nix-env");
        c
    };
    let _ = env_cmd
        .args([
            "-p",
            "/nix/var/nix/profiles/system",
            "--delete-generations",
            &delete_arg,
        ])
        .status();

    let mut gc_cmd = if is_root() {
        Command::new("nix-collect-garbage")
    } else {
        let mut c = Command::new("sudo");
        c.arg("nix-collect-garbage");
        c
    };
    let _ = gc_cmd.status();

    if do_optimise {
        let mut opt_cmd = if is_root() {
            Command::new("nix")
        } else {
            let mut c = Command::new("sudo");
            c.arg("nix");
            c
        };
        let _ = opt_cmd.args(["store", "optimise"]).status();
    }

    p.ok("System generations and unreferenced Nix store paths cleaned.");
    EXIT_OK
}

pub fn cmd_passwd(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let doc = load_manifest(&cfg.manifest_path.value).ok();
    let user = args
        .first()
        .filter(|s| !s.starts_with('-'))
        .cloned()
        .or_else(|| {
            doc.and_then(|d| {
                d.get("username")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            })
        })
        .unwrap_or_else(|| "user".into());

    let secrets_dir = cfg.persist_root.value.join("secrets");
    let passwd_file = secrets_dir.join(format!("{}.passwd", user));

    if cfg.dry_run.value {
        p.info(&format!(
            "[dry-run] Would generate yescrypt password hash for '{}' into {} (mode 0600)",
            user,
            passwd_file.display()
        ));
        return EXIT_OK;
    }

    let output = Command::new("mkpasswd").args(["-m", "yescrypt"]).output();
    let Ok(out) = output else {
        p.error("failed to execute mkpasswd");
        return EXIT_FAILURE;
    };
    if !out.status.success() {
        p.error("mkpasswd exited with error");
        return EXIT_FAILURE;
    }
    let hash = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if hash.is_empty() {
        p.error("empty password hash returned");
        return EXIT_FAILURE;
    }

    if let Err(e) = fs::create_dir_all(&secrets_dir) {
        p.error(&format!("failed to create {}: {}", secrets_dir.display(), e));
        return EXIT_FAILURE;
    }
    let _ = fs::set_permissions(&secrets_dir, fs::Permissions::from_mode(0o700));
    if let Err(e) = fs::write(&passwd_file, format!("{}\n", hash)) {
        p.error(&format!(
            "failed to write {}: {}",
            passwd_file.display(),
            e
        ));
        return EXIT_FAILURE;
    }
    let _ = fs::set_permissions(&passwd_file, fs::Permissions::from_mode(0o600));
    p.ok(&format!(
        "Updated persistent password hash at {} (0600)",
        passwd_file.display()
    ));
    EXIT_OK
}

pub fn cmd_settings(cfg: &CliConfig) -> i32 {
    let p = cfg.printer();
    if !cfg.manifest_path.value.exists() {
        p.error(&format!(
            "manifest not found at {}",
            cfg.manifest_path.value.display()
        ));
        return EXIT_FAILURE;
    }
    let editor = env::var("EDITOR")
        .or_else(|_| env::var("VISUAL"))
        .unwrap_or_else(|_| "nvim".into());

    let tmp_edit = env::temp_dir().join(format!("strata-manifest-{}.json", std::process::id()));
    if let Err(e) = fs::copy(&cfg.manifest_path.value, &tmp_edit) {
        p.error(&format!("failed to stage manifest copy: {}", e));
        return EXIT_FAILURE;
    }

    loop {
        let st = Command::new(&editor).arg(&tmp_edit).status();
        if !st.map(|s| s.success()).unwrap_or(false) {
            let _ = fs::remove_file(&tmp_edit);
            p.error("editor exited with non-zero status");
            return EXIT_FAILURE;
        }
        match load_manifest(&tmp_edit) {
            Ok(doc) => match validate_manifest(&doc) {
                Ok(()) => {
                    let rc = save_manifest_atomic(cfg, &doc);
                    let _ = fs::remove_file(&tmp_edit);
                    return match rc {
                        Ok(()) => {
                            p.ok("Manifest validated and saved.");
                            EXIT_OK
                        }
                        Err(code) => code,
                    };
                }
                Err(errs) => {
                    p.error("Manifest validation errors:");
                    for e in errs {
                        eprintln!("  - {}", e);
                    }
                    if !confirm("Re-open editor to fix validation errors?", true, cfg.yes.value) {
                        let _ = fs::remove_file(&tmp_edit);
                        return EXIT_FAILURE;
                    }
                }
            },
            Err(e) => {
                p.error(&e);
                if !confirm("Re-open editor to fix JSON syntax?", true, cfg.yes.value) {
                    let _ = fs::remove_file(&tmp_edit);
                    return EXIT_FAILURE;
                }
            }
        }
    }
}
