//! Systemd service state and boot health diagnostics.
use crate::installer::read_proc_mounts;
use crate::json::JsonValue;
use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

type SystemdUnitTuple = (
    String,
    String,
    String,
    String,
    String,
    String,
    zbus::zvariant::OwnedObjectPath,
    u32,
    String,
    zbus::zvariant::OwnedObjectPath,
);

#[zbus::proxy(
    interface = "org.freedesktop.systemd1.Manager",
    default_service = "org.freedesktop.systemd1",
    default_path = "/org/freedesktop/systemd1",
    gen_async = false,
    gen_blocking = true
)]
trait SystemdManager {
    fn list_units_filtered(&self, states: &[&str]) -> zbus::Result<Vec<SystemdUnitTuple>>;
}

/// Queries failed systemd units via `org.freedesktop.systemd1.Manager.ListUnitsFiltered(["failed"])`
/// over D-Bus (`zbus`), falling back to `systemctl --failed` when the system bus is unavailable.
pub fn query_failed_systemd_units() -> Option<Vec<String>> {
    if let Ok(conn) = zbus::blocking::Connection::system() {
        if let Ok(proxy) = SystemdManagerProxy::new(&conn) {
            if let Ok(units) = proxy.list_units_filtered(&["failed"]) {
                let mut names: Vec<String> = units.into_iter().map(|(name, ..)| name).collect();
                names.sort();
                return Some(names);
            }
        }
    }

    match Command::new("systemctl")
        .args(["--failed", "--no-legend", "--plain"])
        .output()
    {
        Ok(out) if out.status.success() => {
            Some(parse_failed_units(&String::from_utf8_lossy(&out.stdout)))
        }
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootHealthReport {
    pub ok: bool,
    pub timestamp_utc: String,
    pub kernel: String,
    pub root_fs: String,
    pub persist_fs: String,
    pub persist_ok: bool,
    #[serde(default)]
    pub failed_units: Vec<String>,
}

pub fn parse_boot_health_json(raw: &str) -> Option<BootHealthReport> {
    serde_json::from_str::<BootHealthReport>(raw).ok()
}

pub fn read_boot_health() -> Option<BootHealthReport> {
    let raw = fs::read_to_string("/run/strata/boot-health.json").ok()?;
    parse_boot_health_json(&raw)
}

pub fn parse_failed_units(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            // Strip optional bullet character `●` if present
            let clean = trimmed.trim_start_matches('●').trim();
            clean.split_whitespace().next().map(|s| s.to_string())
        })
        .collect()
}

pub fn unescape_proc_mount_path(raw: &str) -> String {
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

pub fn read_mounted_paths() -> HashSet<String> {
    read_proc_mounts()
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1).map(unescape_proc_mount_path))
        .collect()
}

pub fn read_builtin_persistence_ledger() -> Option<JsonValue> {
    let ledger_path = std::env::var("STRATA_PERSISTENCE_JSON")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/etc/strata/persistence.json"));
    let raw = fs::read_to_string(&ledger_path).ok()?;
    JsonValue::parse(&raw).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_systemctl_parsers() {
        let failed = parse_failed_units("  strata-foo.service loaded failed failed Foo\n● bar.service loaded failed failed Bar\n");
        assert_eq!(failed, vec!["strata-foo.service", "bar.service"]);
        assert!(parse_failed_units("\n  \n").is_empty());

        let bh_raw = r#"{"ok":true,"timestampUtc":"2026-11-27T22:00:00Z","kernel":"7.3.1","rootFs":"tmpfs","persistFs":"btrfs","persistOk":true,"failedUnits":[]}"#;
        let bh = parse_boot_health_json(bh_raw).expect("valid boot health json");
        assert!(bh.ok && bh.persist_ok && bh.failed_units.is_empty());
        assert_eq!(bh.root_fs, "tmpfs");
        assert_eq!(bh.persist_fs, "btrfs");
        assert!(parse_boot_health_json("not json").is_none());
    }
}
