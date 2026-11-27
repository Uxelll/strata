//! Persistent Control Center Operation Audit History.
//!
//! Stores bounded (max 120) timestamped operation records atomically in
//! `$XDG_STATE_HOME/strata/history.json` (or `$HOME/.local/state/strata/history.json`)
//! with mode `0600`. Overridable via `STRATA_HISTORY_FILE` for hermetic tests.

use crate::json::JsonValue;
use crate::lock::{format_unix_timestamp_utc, now_unix_secs, write_private_file_atomic};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_HISTORY_ENTRIES: usize = 120;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationRecord {
    pub timestamp_utc: String,
    pub epoch_secs: u64,
    pub category: String,
    pub action: String,
    pub target: String,
    pub ok: bool,
    pub dry_run: bool,
    pub summary: String,
}

pub fn resolve_history_path() -> Option<PathBuf> {
    if let Ok(explicit) = env::var("STRATA_HISTORY_FILE") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    if let Ok(xdg) = env::var("XDG_STATE_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("strata/history.json"));
        }
    }
    env::var("HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|home| PathBuf::from(home).join(".local/state/strata/history.json"))
}

fn parse_records(raw: &str) -> Vec<OperationRecord> {
    let Ok(doc) = JsonValue::parse(raw) else {
        return Vec::new();
    };
    let Some(arr) = doc.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .map(|item| {
            let epoch_secs = item
                .get("epochSecs")
                .and_then(|v| v.as_f64())
                .map(|n| n.max(0.0) as u64)
                .unwrap_or(0);
            let timestamp_utc = item
                .get("timestampUtc")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format_unix_timestamp_utc(epoch_secs));
            let category = item
                .get("category")
                .and_then(|v| v.as_str())
                .unwrap_or("system")
                .to_string();
            let action = item
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let target = item
                .get("target")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let ok = item.get("ok").and_then(|v| v.as_bool()).unwrap_or(true);
            let dry_run = item
                .get("dryRun")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let summary = item
                .get("summary")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            OperationRecord {
                timestamp_utc,
                epoch_secs,
                category,
                action,
                target,
                ok,
                dry_run,
                summary,
            }
        })
        .collect()
}

fn encode_records(records: &[OperationRecord]) -> String {
    let items: Vec<JsonValue> = records
        .iter()
        .map(|r| {
            JsonValue::Object(vec![
                (
                    "timestampUtc".into(),
                    JsonValue::String(r.timestamp_utc.clone()),
                ),
                ("epochSecs".into(), JsonValue::Number(r.epoch_secs as f64)),
                ("category".into(), JsonValue::String(r.category.clone())),
                ("action".into(), JsonValue::String(r.action.clone())),
                ("target".into(), JsonValue::String(r.target.clone())),
                ("ok".into(), JsonValue::Bool(r.ok)),
                ("dryRun".into(), JsonValue::Bool(r.dry_run)),
                ("summary".into(), JsonValue::String(r.summary.clone())),
            ])
        })
        .collect();
    format!("{}\n", JsonValue::Array(items).to_string_pretty())
}

pub fn record_operation_at(
    path: Option<&Path>,
    category: &str,
    action: &str,
    target: &str,
    ok: bool,
    dry_run: bool,
    summary: &str,
) {
    let Some(p) = path else {
        return;
    };
    let clean_summary = summary
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or(summary.trim())
        .chars()
        .take(220)
        .collect::<String>();
    if clean_summary.is_empty() {
        return;
    }

    let mut records = fs::read_to_string(p)
        .map(|raw| parse_records(&raw))
        .unwrap_or_default();

    let epoch_secs = now_unix_secs();
    records.push(OperationRecord {
        timestamp_utc: format_unix_timestamp_utc(epoch_secs),
        epoch_secs,
        category: category.trim().to_string(),
        action: action.trim().to_string(),
        target: target.trim().to_string(),
        ok,
        dry_run,
        summary: clean_summary,
    });

    if records.len() > MAX_HISTORY_ENTRIES {
        let drop_n = records.len() - MAX_HISTORY_ENTRIES;
        records.drain(..drop_n);
    }

    let payload = encode_records(&records);
    let _ = write_private_file_atomic(p, payload.as_bytes());
}

pub fn record_operation(
    category: &str,
    action: &str,
    target: &str,
    ok: bool,
    dry_run: bool,
    summary: &str,
) {
    let path = resolve_history_path();
    record_operation_at(
        path.as_deref(),
        category,
        action,
        target,
        ok,
        dry_run,
        summary,
    );
}

pub fn load_history_at(path: Option<&Path>, limit: usize) -> Vec<OperationRecord> {
    let Some(p) = path else {
        return Vec::new();
    };
    let Ok(raw) = fs::read_to_string(p) else {
        return Vec::new();
    };
    let mut records = parse_records(&raw);
    records.reverse();
    if limit > 0 && records.len() > limit {
        records.truncate(limit);
    }
    records
}

pub fn load_history(limit: usize) -> Vec<OperationRecord> {
    let path = resolve_history_path();
    load_history_at(path.as_deref(), limit)
}

pub fn load_history_for_categories(categories: &[&str], limit: usize) -> Vec<OperationRecord> {
    let mut filtered: Vec<OperationRecord> = load_history(MAX_HISTORY_ENTRIES)
        .into_iter()
        .filter(|r| categories.contains(&r.category.as_str()))
        .collect();
    if limit > 0 && filtered.len() > limit {
        filtered.truncate(limit);
    }
    filtered
}

pub fn clear_history_at(path: Option<&Path>) -> Result<String, String> {
    let Some(p) = path else {
        return Err("Unable to determine history file path.".into());
    };
    if p.exists() {
        write_private_file_atomic(p, b"[]\n")
            .map_err(|e| format!("failed to clear history {}: {}", p.display(), e))?;
    }
    Ok("Cleared Control Center operation history.".into())
}

pub fn clear_history() -> Result<String, String> {
    let path = resolve_history_path();
    clear_history_at(path.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_history_record_order_cap_filter_and_clear() {
        let dir = env::temp_dir().join(format!("strata-history-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.json");

        for i in 0..130usize {
            let cat = if i % 2 == 0 { "packages" } else { "profiles" };
            record_operation_at(
                Some(&path),
                cat,
                "save",
                "manifest",
                true,
                false,
                &format!("Event {}", i),
            );
        }

        let all = load_history_at(Some(&path), 0);
        assert_eq!(all.len(), MAX_HISTORY_ENTRIES);
        assert_eq!(all[0].summary, "Event 129");
        assert_eq!(all[MAX_HISTORY_ENTRIES - 1].summary, "Event 10");

        let top5 = load_history_at(Some(&path), 5);
        assert_eq!(top5.len(), 5);

        clear_history_at(Some(&path)).unwrap();
        assert!(load_history_at(Some(&path), 10).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
