//! Persistent State Btrfs Snapshot Manager (`/persist/.snapshots`).
//! Manages read-only point-in-time Btrfs snapshots of `/persist`.

use crate::config::AppConfig;
use crate::lock::{
    ensure_dir_exists, ensure_no_symlink_components, ensure_subtree_has_no_symlinks,
    format_unix_timestamp_utc, is_root, is_writable_path, privileged_command, run_priv_op,
    unique_snapshot_path,
};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotItem {
    pub name: String,
    pub full_path: PathBuf,
    pub created_utc: String,
}

pub fn snapshot_dir(cfg: &AppConfig) -> PathBuf {
    cfg.persist_root.value.join(".snapshots")
}

pub fn list_snapshots(cfg: &AppConfig) -> Vec<SnapshotItem> {
    let dir = snapshot_dir(cfg);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut items: Vec<(SystemTime, SnapshotItem)> = entries
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_type()
                .map(|t| t.is_dir() && !t.is_symlink())
                .unwrap_or(false)
        })
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let full_path = e.path();
            let mtime = fs::symlink_metadata(&full_path)
                .and_then(|m| m.modified())
                .unwrap_or(UNIX_EPOCH);
            let secs = mtime
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            Some((
                mtime,
                SnapshotItem {
                    full_path,
                    name,
                    created_utc: format_unix_timestamp_utc(secs),
                },
            ))
        })
        .collect();
    items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    items.into_iter().map(|(_, item)| item).collect()
}

pub fn create_snapshot(cfg: &AppConfig, label: &str) -> Result<String, String> {
    let clean_label = if label.trim().is_empty() {
        "manual"
    } else {
        label.trim()
    };
    if clean_label.len() > 48
        || clean_label.starts_with('-')
        || !clean_label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(
            "snapshot label must be 1–48 alphanumeric, '-', or '_' characters (and not start with '-')".into(),
        );
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let name = format!("{}-{}", clean_label, ts);
    let dest = snapshot_dir(cfg).join(&name);

    if cfg.dry_run.value {
        return Ok(format!(
            "[Simulation Mode] Would create read-only Btrfs snapshot {} -> {}",
            cfg.persist_root.value.display(),
            dest.display()
        ));
    }

    if !is_root() && cfg.persist_root.value == Path::new("/persist") {
        let out = run_priv_op("snapshot-create", &["--label", clean_label], None)?;
        return Ok(if out.trim().is_empty() {
            format!("Created read-only Btrfs snapshot {}", dest.display())
        } else {
            out.trim().to_string()
        });
    }

    let snap_dir = snapshot_dir(cfg);
    ensure_dir_exists(&snap_dir)?;
    let dest = unique_snapshot_path(&snap_dir, clean_label, ts)?;
    let mut cmd = privileged_command("btrfs");
    cmd.args(["subvolume", "snapshot", "-r", "--"])
        .arg(&cfg.persist_root.value)
        .arg(&dest);
    let out = cmd
        .output()
        .map_err(|e| format!("failed to run btrfs snapshot: {}", e))?;
    if out.status.success() {
        Ok(format!(
            "Created read-only Btrfs snapshot {}",
            dest.display()
        ))
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(format!(
            "failed to create Btrfs snapshot at {}: {}",
            dest.display(),
            stderr.trim()
        ))
    }
}

pub fn prune_snapshots(cfg: &AppConfig, keep: usize) -> Result<String, String> {
    if !cfg.dry_run.value && !is_root() && cfg.persist_root.value == Path::new("/persist") {
        let keep_str = keep.to_string();
        let out = run_priv_op("snapshot-prune", &["--keep", &keep_str], None)?;
        return Ok(if out.trim().is_empty() {
            format!("Pruned snapshots keeping latest {}", keep)
        } else {
            out.trim().to_string()
        });
    }

    let snaps = list_snapshots(cfg);
    if snaps.len() <= keep {
        return Ok(format!(
            "Snapshot count ({}) is already within retention limit ({}).",
            snaps.len(),
            keep
        ));
    }
    let to_delete = &snaps[..snaps.len() - keep];
    let mut deleted = Vec::new();
    for s in to_delete {
        if cfg.dry_run.value {
            deleted.push(format!("[Simulation] {}", s.name));
            continue;
        }
        let mut cmd = privileged_command("btrfs");
        cmd.args(["subvolume", "delete", "--"]).arg(&s.full_path);
        let out = cmd
            .output()
            .map_err(|e| format!("failed to run btrfs subvolume delete: {}", e))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(format!(
                "failed to delete snapshot {}: {}",
                s.name,
                stderr.trim()
            ));
        }
        deleted.push(s.name.clone());
    }
    Ok(format!(
        "Pruned {} snapshot(s): {}",
        deleted.len(),
        deleted.join(", ")
    ))
}

pub fn restore_snapshot_path(
    cfg: &AppConfig,
    snapshot_name: &str,
    rel_path: &str,
) -> Result<String, String> {
    let name = snapshot_name.trim();
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("invalid snapshot name (expected alphanumeric, '-', or '_')".into());
    }
    let snap_path = snapshot_dir(cfg).join(name);
    if !cfg.dry_run.value {
        let snap_is_dir = fs::symlink_metadata(&snap_path)
            .map(|m| m.file_type().is_dir() && !m.file_type().is_symlink())
            .unwrap_or(false);
        if !snap_is_dir {
            return Err(format!("snapshot '{}' does not exist", snap_path.display()));
        }
    }
    let clean = rel_path.trim().trim_start_matches('/');
    let rel_ok = !clean.is_empty()
        && Path::new(clean)
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
    if !rel_ok {
        return Err(
            "provide a valid relative path inside /persist (e.g. homes/user/.config)".into(),
        );
    }
    let rel = Path::new(clean);
    if matches!(
        rel.components().next(),
        Some(Component::Normal(first)) if first.to_str() == Some(".snapshots")
    ) {
        return Err("refusing to restore over '.snapshots' management directory".into());
    }
    let src = snap_path.join(rel);
    let dst = cfg.persist_root.value.join(rel);
    if cfg.dry_run.value {
        return Ok(format!(
            "[Simulation Mode] Would restore {} -> {}",
            src.display(),
            dst.display()
        ));
    }
    ensure_no_symlink_components(&snap_path, rel)?;
    ensure_no_symlink_components(&cfg.persist_root.value, rel)?;
    ensure_subtree_has_no_symlinks(&dst)?;
    if fs::symlink_metadata(&src).is_err() {
        return Err(format!(
            "source path '{}' does not exist inside snapshot '{}'",
            src.display(),
            name
        ));
    }
    let needs_priv = !is_root() && !dst.parent().map(is_writable_path).unwrap_or(false);
    if needs_priv && cfg.persist_root.value == Path::new("/persist") {
        let out = run_priv_op(
            "snapshot-restore",
            &["--name", name, "--rel-path", clean],
            None,
        )?;
        return Ok(if out.trim().is_empty() {
            format!("Restored {} from snapshot '{}'", dst.display(), name)
        } else {
            out.trim().to_string()
        });
    }
    if let Some(parent) = dst.parent() {
        ensure_dir_exists(parent)?;
    }
    let mut cp_cmd = if needs_priv {
        privileged_command("cp")
    } else {
        Command::new("cp")
    };
    let out = cp_cmd
        .args(["-a", "-T", "--remove-destination", "--reflink=auto", "--"])
        .arg(&src)
        .arg(&dst)
        .output()
        .map_err(|e| format!("failed to invoke cp: {}", e))?;
    if out.status.success() {
        Ok(format!(
            "Restored {} from snapshot '{}'",
            dst.display(),
            name
        ))
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(format!(
            "failed to restore path from snapshot: {}",
            stderr.trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConfigOverrides;
    use std::collections::BTreeMap;

    #[test]
    fn test_restore_rejects_dot_snapshot_and_symlink_escape() {
        let dir = std::env::temp_dir().join(format!("strata-snap-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let persist = dir.join("persist");
        let snap = persist.join(".snapshots/snap1");
        let outside = dir.join("outside");
        fs::create_dir_all(snap.join("homes/alice")).unwrap();
        fs::create_dir_all(persist.join("homes")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(snap.join("homes/alice/file.txt"), "hello").unwrap();
        std::os::unix::fs::symlink(&outside, persist.join("homes/alice")).unwrap();

        let overrides = ConfigOverrides {
            flake_dir: Some(dir.clone()),
            manifest_path: Some(dir.join("manifest.json")),
            persist_root: Some(persist.clone()),
            lock_file: Some(dir.join("strata.lock")),
            ..Default::default()
        };
        let cfg = AppConfig::resolve_with_env(&overrides, &BTreeMap::new()).unwrap();

        assert!(restore_snapshot_path(&cfg, ".", "homes/alice/file.txt").is_err());
        assert!(restore_snapshot_path(&cfg, "snap1", "../escape").is_err());
        assert!(restore_snapshot_path(&cfg, "snap1", ".snapshots").is_err());
        assert!(restore_snapshot_path(&cfg, "snap1", ".snapshots/snap1").is_err());
        let err = restore_snapshot_path(&cfg, "snap1", "homes/alice/file.txt").unwrap_err();
        assert!(
            err.contains("symlink"),
            "expected symlink error, got: {}",
            err
        );

        // Nested pre-existing symlink inside destination subtree must also be rejected
        fs::create_dir_all(snap.join("homes/bob/.config")).unwrap();
        fs::write(snap.join("homes/bob/.config/app.conf"), "hi").unwrap();
        fs::create_dir_all(persist.join("homes/bob/.config")).unwrap();
        std::os::unix::fs::symlink("/etc", persist.join("homes/bob/.config/sub")).unwrap();
        let nested_err = restore_snapshot_path(&cfg, "snap1", "homes/bob/.config").unwrap_err();
        assert!(
            nested_err.contains("symlink"),
            "expected nested symlink error, got: {}",
            nested_err
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_snapshots_sort_and_prune_chronologically() {
        let dir =
            std::env::temp_dir().join(format!("strata-snap-chrono-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let persist = dir.join("persist");
        let newer = persist.join(".snapshots/auto-20261125");
        let older = persist.join(".snapshots/z-old-1");
        fs::create_dir_all(&newer).unwrap();
        fs::create_dir_all(&older).unwrap();

        assert!(Command::new("touch")
            .args(["-t", "202501010000"])
            .arg(&older)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("touch")
            .args(["-t", "202601010000"])
            .arg(&newer)
            .status()
            .unwrap()
            .success());

        let overrides = ConfigOverrides {
            flake_dir: Some(dir.clone()),
            manifest_path: Some(dir.join("manifest.json")),
            persist_root: Some(persist.clone()),
            lock_file: Some(dir.join("strata.lock")),
            dry_run: Some(true),
            ..Default::default()
        };
        let cfg = AppConfig::resolve_with_env(&overrides, &BTreeMap::new()).unwrap();
        let listed: Vec<String> = list_snapshots(&cfg).into_iter().map(|s| s.name).collect();
        assert_eq!(
            listed,
            vec!["z-old-1".to_string(), "auto-20261125".to_string()]
        );

        let pruned = prune_snapshots(&cfg, 1).unwrap();
        assert!(
            pruned.contains("z-old-1"),
            "expected oldest snapshot pruned, got: {}",
            pruned
        );
        assert!(
            !pruned.contains("auto-20261125"),
            "must not prune newest snapshot: {}",
            pruned
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_restore_existing_directory_does_not_nest() {
        let dir = std::env::temp_dir().join(format!("strata-snap-dir-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let persist = dir.join("persist");
        let snap_cfg = persist.join(".snapshots/snap1/homes/alice/.config");
        let live_cfg = persist.join("homes/alice/.config");
        fs::create_dir_all(&snap_cfg).unwrap();
        fs::create_dir_all(&live_cfg).unwrap();
        fs::write(snap_cfg.join("app.conf"), "from-snap").unwrap();
        fs::write(live_cfg.join("app.conf"), "stale").unwrap();

        let overrides = ConfigOverrides {
            flake_dir: Some(dir.clone()),
            manifest_path: Some(dir.join("manifest.json")),
            persist_root: Some(persist.clone()),
            lock_file: Some(dir.join("strata.lock")),
            ..Default::default()
        };
        let cfg = AppConfig::resolve_with_env(&overrides, &BTreeMap::new()).unwrap();

        restore_snapshot_path(&cfg, "snap1", "homes/alice/.config").unwrap();
        assert_eq!(
            fs::read_to_string(live_cfg.join("app.conf")).unwrap(),
            "from-snap"
        );
        assert!(!live_cfg.join(".config").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn property_restore_snapshot_rejects_all_escape_vectors() {
        let dir =
            std::env::temp_dir().join(format!("strata-snap-escape-prop-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let persist = dir.join("persist");
        let outside = dir.join("outside");
        let snap = persist.join(".snapshots/snap1");
        fs::create_dir_all(snap.join("homes/alice")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(snap.join("homes/alice/safe.txt"), "safe").unwrap();
        fs::write(outside.join("sentinel.txt"), "untouched").unwrap();
        std::os::unix::fs::symlink(&outside, snap.join("escape-link")).unwrap();
        std::os::unix::fs::symlink(&outside, persist.join("dest-link")).unwrap();

        let overrides = ConfigOverrides {
            flake_dir: Some(dir.clone()),
            manifest_path: Some(dir.join("manifest.json")),
            persist_root: Some(persist.clone()),
            lock_file: Some(dir.join("strata.lock")),
            ..Default::default()
        };
        let cfg = AppConfig::resolve_with_env(&overrides, &BTreeMap::new()).unwrap();

        for bad_snap in ["", ".", "..", "../outside", "a/b", "snap\0name", "snap..name/x"] {
            assert!(
                restore_snapshot_path(&cfg, bad_snap, "homes/alice/safe.txt").is_err(),
                "adversarial snapshot name accepted: {bad_snap:?}"
            );
        }
        for bad_rel in [
            "",
            ".",
            "..",
            "../outside/sentinel.txt",
            "homes/../../outside/sentinel.txt",
            "/etc/passwd",
            "escape-link",
            "escape-link/sentinel.txt",
            "dest-link/pwned.txt",
            "homes/alice/\0bad",
        ] {
            assert!(
                restore_snapshot_path(&cfg, "snap1", bad_rel).is_err(),
                "adversarial restore path accepted: {bad_rel:?}"
            );
        }
        assert_eq!(
            fs::read_to_string(outside.join("sentinel.txt")).unwrap(),
            "untouched"
        );
        assert!(!outside.join("pwned.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
