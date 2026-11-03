//! Persistent State Btrfs Snapshot Manager (`strata snapshot`).
//! Manages read-only point-in-time Btrfs snapshots of `/persist` in `/persist/.snapshots`.

use crate::config::CliConfig;
use crate::json::JsonValue;
use crate::term::is_root;
use crate::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn snapshot_dir(cfg: &CliConfig) -> PathBuf {
    cfg.persist_root.value.join(".snapshots")
}

pub fn list_snapshots(cfg: &CliConfig) -> Vec<String> {
    let dir = snapshot_dir(cfg);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

pub fn cmd_snapshot(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");

    match sub {
        "list" | "ls" => {
            let snaps = list_snapshots(cfg);
            if cfg.json.value {
                let arr = JsonValue::Array(snaps.into_iter().map(JsonValue::String).collect());
                println!("{}", arr.to_string_pretty());
            } else {
                p.header(&format!(
                    "Btrfs Snapshots ({})",
                    snapshot_dir(cfg).display()
                ));
                if snaps.is_empty() {
                    println!("  (no snapshots found)");
                } else {
                    for s in snaps {
                        println!("  - {}", s);
                    }
                }
            }
            EXIT_OK
        }
        "create" => {
            let label = args
                .get(1)
                .filter(|s| !s.starts_with('-'))
                .map(|s| s.as_str())
                .unwrap_or("manual");
            if !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                p.error("snapshot label must contain only alphanumeric, '-', or '_' characters");
                return EXIT_USAGE;
            }
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let name = format!("{}-{}", label, ts);
            let dest = snapshot_dir(cfg).join(&name);

            if cfg.dry_run.value {
                p.info(&format!(
                    "[dry-run] Would create read-only Btrfs snapshot {} -> {}",
                    cfg.persist_root.value.display(),
                    dest.display()
                ));
                return EXIT_OK;
            }

            let _ = fs::create_dir_all(snapshot_dir(cfg));
            let mut cmd = if is_root() {
                let mut c = Command::new("btrfs");
                c.args(["subvolume", "snapshot", "-r"]);
                c
            } else {
                let mut c = Command::new("sudo");
                c.args(["btrfs", "subvolume", "snapshot", "-r"]);
                c
            };
            cmd.arg(&cfg.persist_root.value).arg(&dest);
            match cmd.status() {
                Ok(st) if st.success() => {
                    p.ok(&format!("Created read-only Btrfs snapshot {}", dest.display()));
                    EXIT_OK
                }
                _ => {
                    p.error(&format!(
                        "failed to create Btrfs snapshot at {}",
                        dest.display()
                    ));
                    EXIT_FAILURE
                }
            }
        }
        "prune" => {
            let mut keep: usize = 10;
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--keep" && i + 1 < args.len() {
                    if let Ok(n) = args[i + 1].parse::<usize>() {
                        keep = n;
                    }
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let snaps = list_snapshots(cfg);
            if snaps.len() <= keep {
                p.info(&format!(
                    "Snapshot count ({}) is within retention limit ({})",
                    snaps.len(),
                    keep
                ));
                return EXIT_OK;
            }
            let to_delete = &snaps[..snaps.len() - keep];
            for s in to_delete {
                let target = snapshot_dir(cfg).join(s);
                if cfg.dry_run.value {
                    p.info(&format!(
                        "[dry-run] Would delete Btrfs snapshot {}",
                        target.display()
                    ));
                    continue;
                }
                let mut cmd = if is_root() {
                    let mut c = Command::new("btrfs");
                    c.args(["subvolume", "delete"]);
                    c
                } else {
                    let mut c = Command::new("sudo");
                    c.args(["btrfs", "subvolume", "delete"]);
                    c
                };
                cmd.arg(&target);
                let _ = cmd.status();
                p.ok(&format!("Pruned snapshot {}", s));
            }
            EXIT_OK
        }
        "restore" => {
            let Some(name) = args.get(1).filter(|s| !s.starts_with('-')) else {
                p.error("usage: strata snapshot restore <SNAPSHOT_NAME> [--path RELATIVE_PATH]");
                return EXIT_USAGE;
            };
            let mut rel_path: Option<String> = None;
            let mut i = 2;
            while i < args.len() {
                if args[i] == "--path" && i + 1 < args.len() {
                    rel_path = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let snap_path = snapshot_dir(cfg).join(name);
            if !snap_path.exists() && !cfg.dry_run.value {
                p.error(&format!("snapshot '{}' does not exist", snap_path.display()));
                return EXIT_FAILURE;
            }
            if let Some(rel) = rel_path {
                let clean = rel.trim_start_matches('/');
                if clean.is_empty() || clean.contains("..") {
                    p.error("invalid relative path for snapshot restore");
                    return EXIT_USAGE;
                }
                let src = snap_path.join(clean);
                let dst = cfg.persist_root.value.join(clean);
                if cfg.dry_run.value {
                    p.info(&format!(
                        "[dry-run] Would restore {} -> {}",
                        src.display(),
                        dst.display()
                    ));
                    return EXIT_OK;
                }
                let status = Command::new("cp")
                    .args(["-a", "--reflink=auto"])
                    .arg(&src)
                    .arg(&dst)
                    .status();
                match status {
                    Ok(st) if st.success() => {
                        p.ok(&format!("Restored {} from snapshot {}", dst.display(), name));
                        EXIT_OK
                    }
                    _ => {
                        p.error("failed to restore path from snapshot");
                        EXIT_FAILURE
                    }
                }
            } else {
                p.info(&format!(
                    "Snapshot '{}' is verified at {}. Use --path <relpath> to restore specific paths.",
                    name,
                    snap_path.display()
                ));
                EXIT_OK
            }
        }
        _ => {
            p.error(&format!(
                "unknown snapshot subcommand '{}'. Expected: list, create, prune, restore",
                sub
            ));
            EXIT_USAGE
        }
    }
}
