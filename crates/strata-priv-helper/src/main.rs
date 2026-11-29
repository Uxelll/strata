//! `strata-priv-helper` — Standalone Zero-GUI Polkit Privileged Operations Helper.
//!
//! Depends ONLY on `strata-core` (zero GPUI, zero GTK, zero GLib, zero UI code).
//! Executes strictly scoped root system operations:
//!   - `write-manifest` (flock + SHA-256 compare-and-swap + Schema v2 validation)
//!   - `write-secret` (mode 0600, symlink-safe, valid crypt hash only)
//!   - `mkdir` / `chmod` / `backup-flake-lock` (strict allowlisted StrataOS paths)
//!   - `activate-closure` / `rebuild` / `rollback` / `clean-generations` / `update-flake`
//!   - `snapshot-create` / `snapshot-prune` / `snapshot-restore`
//!   - `exec-install` / `exec-repair` (reads install plan JSON over stdin pipe; zero `/tmp` secrets)

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{chown, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use strata_core::config::{AppConfig, ConfigOverrides};
use strata_core::installer::{
    encode_ipc_message, ensure_installer_runtime_env, execute_install_pipeline,
    execute_repair_pipeline, IpcMessage,
};
use strata_core::json::JsonValue;
use strata_core::lock::{
    backup_flake_lock_direct, ensure_no_symlink_components, ensure_subtree_has_no_symlinks,
    is_root, sha256_hex, write_secret_file_direct, FileLock, FwupdRefreshSwitchGuard,
    O_NOFOLLOW_FLAG,
};
use strata_core::schema::{is_valid_username, validate_manifest};
use strata_core::state::atomic_write_manifest_file;
use strata_core::ProgressEvent;

const MAX_PRIV_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_PRIV_SECRET_BYTES: u64 = 4096;
const SYSTEM_PROFILE_PATH: &str = "/nix/var/nix/profiles/system";
const CANONICAL_LOCK_PATH: &str = "/run/lock/strata.lock";

fn main() {
    ensure_installer_runtime_env();
    let args: Vec<String> = env::args().collect();
    let op = args.get(1).map(|s| s.as_str()).unwrap_or("");
    let rest = args.get(2..).unwrap_or(&[]);
    if let Err(e) = handle_priv_op(op, rest) {
        eprintln!("{}", e);
        std::process::exit(1);
    }
}

#[derive(Default)]
struct ParsedFlags {
    values: BTreeMap<String, String>,
    bools: BTreeSet<String>,
}

impl ParsedFlags {
    fn get(&self, flag: &str) -> Option<&str> {
        self.values.get(flag).map(|s| s.as_str())
    }
    fn has(&self, flag: &str) -> bool {
        self.bools.contains(flag)
    }
}

fn parse_flags(
    args: &[String],
    value_flags: &[&str],
    bool_flags: &[&str],
) -> Result<ParsedFlags, String> {
    let mut parsed = ParsedFlags::default();
    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        if value_flags.contains(&arg) {
            if parsed.values.contains_key(arg) {
                return Err(format!("duplicate flag '{}'", arg));
            }
            let Some(val) = args.get(i + 1) else {
                return Err(format!("flag '{}' requires a value", arg));
            };
            parsed.values.insert(arg.to_string(), val.clone());
            i += 2;
        } else if bool_flags.contains(&arg) {
            if !parsed.bools.insert(arg.to_string()) {
                return Err(format!("duplicate flag '{}'", arg));
            }
            i += 1;
        } else {
            return Err(format!("unexpected argument or unknown flag '{}'", arg));
        }
    }
    Ok(parsed)
}

fn validate_clean_abs_path(raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\n') || raw.contains('\r') {
        return Err("path contains invalid control characters".into());
    }
    let p = Path::new(raw);
    if !p.is_absolute() {
        return Err(format!("path '{}' must be absolute", raw));
    }
    let mut normalized = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::RootDir => normalized.push("/"),
            Component::Normal(seg) => {
                normalized.push(seg);
                if let Ok(meta) = fs::symlink_metadata(&normalized) {
                    if meta.file_type().is_symlink() {
                        return Err(format!(
                            "refusing to traverse or operate on symlink '{}'",
                            normalized.display()
                        ));
                    }
                }
            }
            Component::CurDir | Component::ParentDir | Component::Prefix(_) => {
                return Err(format!(
                    "path '{}' must be normalized without '.' or '..' components",
                    raw
                ));
            }
        }
    }
    Ok(normalized)
}

fn validate_priv_manifest_target(raw: &str) -> Result<PathBuf, String> {
    let p = validate_clean_abs_path(raw)?;
    let allowed = [
        Path::new("/persist/etc/nixos/manifest.json"),
        Path::new("/etc/nixos/manifest.json"),
    ];
    if !allowed.contains(&p.as_path()) {
        return Err(format!(
            "refusing write-manifest to '{}': only /persist/etc/nixos/manifest.json or /etc/nixos/manifest.json is permitted",
            p.display()
        ));
    }
    Ok(p)
}

fn validate_priv_lock_path(raw: &str) -> Result<PathBuf, String> {
    let p = validate_clean_abs_path(raw)?;
    if p != Path::new(CANONICAL_LOCK_PATH) {
        return Err(format!(
            "refusing lock file '{}': only /run/lock/strata.lock is permitted",
            p.display()
        ));
    }
    Ok(p)
}

fn validate_priv_secret_path(raw: &str) -> Result<PathBuf, String> {
    let p = validate_clean_abs_path(raw)?;
    let parent = p.parent().unwrap_or_else(|| Path::new(""));
    if parent != Path::new("/persist/secrets") {
        return Err(format!(
            "refusing write-secret to '{}': secrets must reside under /persist/secrets",
            p.display()
        ));
    }
    let fname = p
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "invalid secret filename".to_string())?;
    let user = fname.strip_suffix(".passwd").ok_or_else(|| {
        format!(
            "refusing write-secret to '{}': filename must be <username>.passwd",
            p.display()
        )
    })?;
    if !is_valid_username(user) {
        return Err(format!(
            "refusing write-secret for invalid or reserved username '{}'",
            user
        ));
    }
    Ok(p)
}

fn validate_priv_mkdir_path(raw: &str) -> Result<PathBuf, String> {
    let p = validate_clean_abs_path(raw)?;
    let allowed = [
        Path::new("/persist/.snapshots"),
        Path::new("/persist/secrets"),
        Path::new("/persist/etc/nixos"),
        Path::new("/run/lock"),
    ];
    if !allowed.contains(&p.as_path()) {
        return Err(format!(
            "refusing mkdir on '{}': path is outside permitted StrataOS directories",
            p.display()
        ));
    }
    Ok(p)
}

fn validate_priv_chmod(raw_path: &str, mode: u32) -> Result<PathBuf, String> {
    if (mode & !0o777) != 0 {
        return Err(format!(
            "refusing chmod {:04o}: special permission bits (setuid/setgid/sticky) are forbidden",
            mode
        ));
    }
    let p = validate_clean_abs_path(raw_path)?;
    if p == Path::new("/persist/secrets") && mode == 0o700 {
        return Ok(p);
    }
    if p == Path::new("/persist/.snapshots") && matches!(mode, 0o700 | 0o750) {
        return Ok(p);
    }
    if (p == Path::new("/persist/etc/nixos/manifest.json")
        || p == Path::new("/etc/nixos/manifest.json"))
        && mode == 0o644
    {
        return Ok(p);
    }
    if validate_priv_secret_path(raw_path).is_ok() && mode == 0o600 {
        return Ok(p);
    }
    Err(format!(
        "refusing chmod {:04o} on '{}': path/mode pair is not permitted",
        mode,
        p.display()
    ))
}

fn validate_priv_flake_dir(raw: &str) -> Result<PathBuf, String> {
    let p = validate_clean_abs_path(raw)?;
    let allowed = [Path::new("/persist/etc/nixos"), Path::new("/etc/nixos")];
    if !allowed.contains(&p.as_path()) {
        return Err(format!(
            "refusing flake operation in '{}': only /persist/etc/nixos or /etc/nixos is permitted",
            p.display()
        ));
    }
    Ok(p)
}

fn validate_priv_installer_flake_dir(raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\n') || raw.contains('\r') {
        return Err("path contains invalid control characters".into());
    }
    let p = Path::new(raw);
    if !p.is_absolute() {
        return Err(format!("path '{}' must be absolute", raw));
    }
    if !p
        .components()
        .all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
    {
        return Err(format!(
            "path '{}' must be normalized without '.' or '..' components",
            raw
        ));
    }
    // NixOS LiveCD bundles `/etc/strata/flake -> /etc/static/strata/flake -> /nix/store/...`,
    // so resolve the directory symlink first, then verify the canonical target contains a real `flake.nix`.
    let canon = fs::canonicalize(p).map_err(|e| {
        format!(
            "refusing installer flake directory '{}': failed to resolve directory ({})",
            p.display(),
            e
        )
    })?;
    let dir_meta = fs::symlink_metadata(&canon).map_err(|e| {
        format!(
            "refusing installer flake directory '{}': {}",
            canon.display(),
            e
        )
    })?;
    if !dir_meta.file_type().is_dir() {
        return Err(format!(
            "refusing installer flake directory '{}': resolved path is not a directory",
            canon.display()
        ));
    }
    let flake_nix = canon.join("flake.nix");
    let flake_meta = fs::symlink_metadata(&flake_nix).map_err(|_| {
        format!(
            "refusing installer flake directory '{}': flake.nix not found",
            canon.display()
        )
    })?;
    if !flake_meta.file_type().is_file() {
        return Err(format!(
            "refusing installer flake directory '{}': flake.nix must be a regular file",
            canon.display()
        ));
    }
    Ok(canon)
}

fn validate_priv_target_root(raw: &str) -> Result<PathBuf, String> {
    let p = validate_clean_abs_path(raw)?;
    if !p.starts_with("/mnt") {
        return Err(format!(
            "refusing target root '{}': target mount root must be /mnt or beneath /mnt",
            p.display()
        ));
    }
    Ok(p)
}

fn validate_priv_store_path(raw: &str) -> Result<PathBuf, String> {
    let p = validate_clean_abs_path(raw)?;
    if !p.starts_with("/nix/store/") {
        return Err(format!(
            "refusing non-store path '{}': expected /nix/store/<drv>",
            p.display()
        ));
    }
    let canon = fs::canonicalize(&p).map_err(|e| {
        format!(
            "failed to canonicalize store closure '{}': {}",
            p.display(),
            e
        )
    })?;
    if !canon.starts_with("/nix/store/") {
        return Err(format!(
            "refusing closure escaping /nix/store/: {}",
            canon.display()
        ));
    }
    let switch_bin = canon.join("bin/switch-to-configuration");
    let switch_canon = fs::canonicalize(&switch_bin).map_err(|e| {
        format!(
            "missing switch-to-configuration inside closure '{}': {}",
            canon.display(),
            e
        )
    })?;
    if !switch_canon.starts_with("/nix/store/") || !switch_canon.is_file() {
        return Err(format!(
            "refusing switch-to-configuration outside /nix/store/: {}",
            switch_canon.display()
        ));
    }
    Ok(canon)
}

fn validate_priv_action(raw: &str) -> Result<&str, String> {
    match raw {
        "switch" | "boot" => Ok(raw),
        _ => Err(format!(
            "invalid action '{}': expected 'switch' or 'boot'",
            raw
        )),
    }
}

fn validate_priv_delete_arg(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed == "old" {
        return Ok("old".into());
    }
    if let Some(count) = trimmed.strip_prefix('+') {
        let n: usize = count
            .parse()
            .map_err(|_| format!("invalid generation count '{}'", raw))?;
        if n >= 1 {
            return Ok(format!("+{}", n));
        }
    }
    if let Some(days) = trimmed.strip_suffix('d') {
        let n: u32 = days
            .parse()
            .map_err(|_| format!("invalid retention duration '{}'", raw))?;
        if n >= 1 {
            return Ok(format!("{}d", n));
        }
    }
    Err(format!(
        "invalid --delete-arg '{}': expected '+<N>', 'old', or '<N>d'",
        raw
    ))
}

fn validate_priv_snapshot_token(raw: &str, label: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(format!(
            "invalid {} '{}': expected 1..64 characters of [A-Za-z0-9_-]",
            label, raw
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_priv_rel_persist_path(raw: &str) -> Result<PathBuf, String> {
    let clean = raw.trim().trim_start_matches('/');
    if clean.is_empty() || clean.contains('\0') || clean.contains('\n') || clean.contains('\r') {
        return Err("relative restore path is empty or contains invalid characters".into());
    }
    let rel = Path::new(clean);
    if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(format!(
            "relative restore path '{}' must contain only normal segments",
            raw
        ));
    }
    if matches!(
        rel.components().next(),
        Some(Component::Normal(first)) if first.to_str() == Some(".snapshots")
    ) {
        return Err("refusing to restore over '.snapshots' management directory".into());
    }
    Ok(rel.to_path_buf())
}

fn lookup_group_gid(group_name: &str) -> Option<u32> {
    let raw = fs::read_to_string("/etc/group").ok()?;
    for line in raw.lines() {
        let mut parts = line.split(':');
        let name = parts.next()?;
        let _pw = parts.next()?;
        let gid_str = parts.next()?;
        if name == group_name {
            return gid_str.parse::<u32>().ok();
        }
    }
    None
}

fn ensure_snapshots_dir_priv() -> Result<PathBuf, String> {
    let dir = PathBuf::from("/persist/.snapshots");
    let _ = validate_clean_abs_path("/persist/.snapshots")?;
    fs::create_dir_all(&dir).map_err(|e| format!("failed to create {}: {}", dir.display(), e))?;
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW_FLAG)
        .open(&dir)
        .map_err(|e| format!("failed to open {} safely: {}", dir.display(), e))?;
    f.set_permissions(fs::Permissions::from_mode(0o750))
        .map_err(|e| format!("failed to set mode 0750 on {}: {}", dir.display(), e))?;
    if is_root() {
        if let Some(wheel_gid) = lookup_group_gid("wheel") {
            let _ = chown(&dir, Some(0), Some(wheel_gid));
        }
    }
    Ok(dir)
}

fn format_checked_command_error(label: &str, status: std::process::ExitStatus) -> String {
    if status.code() == Some(4)
        && (label == "switch-to-configuration" || label.starts_with("nixos-rebuild"))
    {
        return format!(
            "{} exited with status 4 (new generation was activated, but one or more systemd units failed — see unit status above)",
            label
        );
    }
    format!("{} exited with status {}", label, status)
}

fn run_checked_command(cmd: &mut Command, label: &str) -> Result<(), String> {
    let status = cmd
        .status()
        .map_err(|e| format!("failed to launch {}: {}", label, e))?;
    if status.success() {
        Ok(())
    } else {
        Err(format_checked_command_error(label, status))
    }
}

fn validate_priv_manifest_payload(buf: &[u8]) -> Result<(), String> {
    let raw = std::str::from_utf8(buf)
        .map_err(|_| "manifest payload must be valid UTF-8 JSON".to_string())?;
    let doc =
        JsonValue::parse(raw).map_err(|e| format!("manifest payload is not valid JSON: {}", e))?;
    validate_manifest(&doc).map_err(|errs| {
        format!(
            "manifest payload failed Schema v2 validation: {}",
            errs.join("; ")
        )
    })
}

fn validate_priv_secret_payload(buf: &[u8]) -> Result<String, String> {
    let raw =
        std::str::from_utf8(buf).map_err(|_| "secret payload must be valid UTF-8".to_string())?;
    let trimmed = raw.trim();
    let valid_prefix = trimmed.starts_with("$y$")
        || trimmed.starts_with("$6$")
        || trimmed.starts_with("$5$")
        || trimmed.starts_with("$2b$")
        || trimmed.starts_with("$2y$")
        || trimmed.starts_with("$2a$");
    let valid_chars = trimmed.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'$' | b'.' | b'/' | b'_' | b'-' | b'+' | b'=')
    });
    let field_count = trimmed.split('$').filter(|s| !s.is_empty()).count();
    if !valid_prefix
        || !valid_chars
        || field_count < 3
        || trimmed.len() < 16
        || trimmed.contains("strataSalt")
    {
        return Err("secret payload must be a valid single-line crypt password hash".into());
    }
    Ok(format!("{}\n", trimmed))
}

fn read_bounded_stdin(limit: u64, label: &str) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    io::stdin()
        .take(limit + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("failed to read {} from stdin: {}", label, e))?;
    if buf.len() as u64 > limit {
        return Err(format!(
            "{} payload exceeds maximum allowed size ({} bytes)",
            label, limit
        ));
    }
    Ok(buf)
}

fn verify_expected_hash(target: &Path, expected: &str) -> Result<(), String> {
    let actual = match OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW_FLAG)
        .open(target)
    {
        Ok(mut f) => {
            let mut bytes = Vec::new();
            f.read_to_end(&mut bytes).map_err(|e| {
                format!(
                    "failed to read {} for compare-and-swap check: {}",
                    target.display(),
                    e
                )
            })?;
            sha256_hex(&bytes)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => "absent".to_string(),
        Err(e) => {
            return Err(format!(
                "failed to open {} safely for compare-and-swap check: {}",
                target.display(),
                e
            ));
        }
    };
    if actual != expected {
        return Err(format!(
            "concurrent modification detected on {}: file changed since read; reload and retry",
            target.display()
        ));
    }
    Ok(())
}

pub fn handle_priv_op(op: &str, args: &[String]) -> Result<(), String> {
    match op {
        "write-manifest" => {
            let flags = parse_flags(args, &["--target", "--lock-file", "--expected-hash"], &[])?;
            let target_raw = flags
                .get("--target")
                .ok_or_else(|| "write-manifest requires --target <path>".to_string())?;
            let _ = validate_priv_manifest_target(target_raw)?;
            let lock_path = match flags.get("--lock-file") {
                Some(lp) => validate_priv_lock_path(lp)?,
                None => PathBuf::from(CANONICAL_LOCK_PATH),
            };
            let expected_hash = flags.get("--expected-hash");
            let buf = read_bounded_stdin(MAX_PRIV_MANIFEST_BYTES, "manifest")?;
            validate_priv_manifest_payload(&buf)?;
            let _lock = FileLock::acquire_strict(&lock_path, true)?;
            // Re-validate path after acquiring lock to eliminate pre-lock symlink race
            let target = validate_priv_manifest_target(target_raw)?;
            if let Some(exp) = expected_hash {
                verify_expected_hash(&target, exp)?;
            }
            atomic_write_manifest_file(&target, &buf)
                .map_err(|e| format!("failed to write {}: {}", target.display(), e))?;
            Ok(())
        }
        "write-secret" => {
            let flags = parse_flags(args, &["--path"], &[])?;
            let path_raw = flags
                .get("--path")
                .ok_or_else(|| "write-secret requires --path <path>".to_string())?;
            let path = validate_priv_secret_path(path_raw)?;
            let buf = read_bounded_stdin(MAX_PRIV_SECRET_BYTES, "secret")?;
            let normalized = validate_priv_secret_payload(&buf)?;
            write_secret_file_direct(&path, normalized.as_bytes())
                .map_err(|e| format!("failed to write {}: {}", path.display(), e))
        }
        "mkdir" => {
            let flags = parse_flags(args, &["--path"], &[])?;
            let path_raw = flags
                .get("--path")
                .ok_or_else(|| "mkdir requires --path <path>".to_string())?;
            let path = validate_priv_mkdir_path(path_raw)?;
            fs::create_dir_all(&path)
                .map_err(|e| format!("failed to create {}: {}", path.display(), e))?;
            let f = OpenOptions::new()
                .read(true)
                .custom_flags(O_NOFOLLOW_FLAG)
                .open(&path)
                .map_err(|e| format!("failed to open {} safely: {}", path.display(), e))?;
            if path == Path::new("/persist/secrets") {
                f.set_permissions(fs::Permissions::from_mode(0o700))
                    .map_err(|e| format!("failed to set mode 0700 on {}: {}", path.display(), e))?;
            } else if path == Path::new("/persist/.snapshots") {
                f.set_permissions(fs::Permissions::from_mode(0o750))
                    .map_err(|e| format!("failed to set mode 0750 on {}: {}", path.display(), e))?;
                if is_root() {
                    if let Some(wheel_gid) = lookup_group_gid("wheel") {
                        let _ = chown(&path, Some(0), Some(wheel_gid));
                    }
                }
            }
            Ok(())
        }
        "chmod" => {
            let flags = parse_flags(args, &["--path", "--mode"], &[])?;
            let path_raw = flags
                .get("--path")
                .ok_or_else(|| "chmod requires --path <path>".to_string())?;
            let mode_str = flags
                .get("--mode")
                .ok_or_else(|| "chmod requires --mode <octal>".to_string())?;
            let mode = u32::from_str_radix(mode_str, 8)
                .map_err(|e| format!("invalid octal mode '{}': {}", mode_str, e))?;
            let path = validate_priv_chmod(path_raw, mode)?;
            let f = OpenOptions::new()
                .read(true)
                .custom_flags(O_NOFOLLOW_FLAG)
                .open(&path)
                .map_err(|e| format!("failed to open {} safely: {}", path.display(), e))?;
            f.set_permissions(fs::Permissions::from_mode(mode))
                .map_err(|e| format!("failed to chmod {:04o} {}: {}", mode, path.display(), e))
        }
        "backup-flake-lock" => {
            let flags = parse_flags(args, &["--flake-dir", "--keep"], &[])?;
            let dir_raw = flags
                .get("--flake-dir")
                .ok_or_else(|| "backup-flake-lock requires --flake-dir <dir>".to_string())?;
            let flake_dir = validate_priv_flake_dir(dir_raw)?;
            let keep: usize = match flags.get("--keep") {
                Some(raw) => raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --keep count '{}'", raw))?,
                None => 5,
            };
            if !(1..=50).contains(&keep) {
                return Err(format!("--keep must be between 1 and 50 (got {})", keep));
            }
            let _lock = FileLock::acquire_strict(Path::new(CANONICAL_LOCK_PATH), true)?;
            backup_flake_lock_direct(&flake_dir, keep)
        }
        "activate-closure" => {
            let flags = parse_flags(args, &["--store-path", "--action"], &[])?;
            let store_raw = flags
                .get("--store-path")
                .ok_or_else(|| "activate-closure requires --store-path <path>".to_string())?;
            let action_raw = flags
                .get("--action")
                .ok_or_else(|| "activate-closure requires --action <switch|boot>".to_string())?;
            let action = validate_priv_action(action_raw)?;
            let canonical = validate_priv_store_path(store_raw)?;
            let _lock = FileLock::acquire_strict(Path::new(CANONICAL_LOCK_PATH), true)?;

            let mut set_cmd = Command::new("nix-env");
            set_cmd
                .args(["-p", SYSTEM_PROFILE_PATH, "--set"])
                .arg(&canonical);
            run_checked_command(&mut set_cmd, "nix-env --set")?;

            let _fwupd_guard = FwupdRefreshSwitchGuard::enter_for_action(action);
            let mut act_cmd = Command::new(canonical.join("bin/switch-to-configuration"));
            act_cmd.arg(action);
            run_checked_command(&mut act_cmd, "switch-to-configuration")
        }
        "rebuild" => {
            let flags = parse_flags(args, &["--flake-dir", "--action"], &[])?;
            let dir_raw = flags
                .get("--flake-dir")
                .ok_or_else(|| "rebuild requires --flake-dir <dir>".to_string())?;
            let action_raw = flags
                .get("--action")
                .ok_or_else(|| "rebuild requires --action <switch|boot>".to_string())?;
            let flake_dir = validate_priv_flake_dir(dir_raw)?;
            let action = validate_priv_action(action_raw)?;
            let _lock = FileLock::acquire_strict(Path::new(CANONICAL_LOCK_PATH), true)?;
            let _fwupd_guard = FwupdRefreshSwitchGuard::enter_for_action(action);
            let flake_ref = format!("path:{}#strata", flake_dir.display());
            let mut cmd = Command::new("nixos-rebuild");
            cmd.args([action, "--flake", &flake_ref]);
            run_checked_command(&mut cmd, "nixos-rebuild")
        }
        "rollback" => {
            let flags = parse_flags(args, &["--generation"], &[])?;
            let gen_opt = match flags.get("--generation") {
                Some(raw) => {
                    let g: u64 = raw
                        .parse()
                        .map_err(|_| format!("invalid generation number '{}'", raw))?;
                    if g == 0 {
                        return Err("generation number must be positive".into());
                    }
                    Some(g)
                }
                None => None,
            };
            let _lock = FileLock::acquire_strict(Path::new(CANONICAL_LOCK_PATH), true)?;
            let _fwupd_guard = FwupdRefreshSwitchGuard::enter_for_action("switch");
            if let Some(gen_id) = gen_opt {
                let mut sw_cmd = Command::new("nix-env");
                sw_cmd.args([
                    "-p",
                    SYSTEM_PROFILE_PATH,
                    "--switch-generation",
                    &gen_id.to_string(),
                ]);
                run_checked_command(&mut sw_cmd, "nix-env --switch-generation")?;

                let mut act_cmd =
                    Command::new("/nix/var/nix/profiles/system/bin/switch-to-configuration");
                act_cmd.arg("switch");
                run_checked_command(&mut act_cmd, "switch-to-configuration")
            } else {
                let mut cmd = Command::new("nixos-rebuild");
                cmd.args(["switch", "--rollback"]);
                run_checked_command(&mut cmd, "nixos-rebuild --rollback")
            }
        }
        "clean-generations" => {
            let flags = parse_flags(args, &["--delete-arg"], &["--optimise"])?;
            let del_raw = flags
                .get("--delete-arg")
                .ok_or_else(|| "clean-generations requires --delete-arg <arg>".to_string())?;
            let delete_arg = validate_priv_delete_arg(del_raw)?;
            let optimise = flags.has("--optimise");
            let _lock = FileLock::acquire_strict(Path::new(CANONICAL_LOCK_PATH), true)?;

            let mut env_cmd = Command::new("nix-env");
            env_cmd.args([
                "-p",
                SYSTEM_PROFILE_PATH,
                "--delete-generations",
                &delete_arg,
            ]);
            run_checked_command(&mut env_cmd, "nix-env --delete-generations")?;

            let mut gc_cmd = Command::new("nix-collect-garbage");
            run_checked_command(&mut gc_cmd, "nix-collect-garbage")?;

            if optimise {
                let mut opt_cmd = Command::new("nix");
                opt_cmd.args([
                    "--extra-experimental-features",
                    "nix-command flakes",
                    "store",
                    "optimise",
                ]);
                run_checked_command(&mut opt_cmd, "nix store optimise")?;
            }
            Ok(())
        }
        "update-flake" => {
            let flags = parse_flags(args, &["--flake-dir"], &["--commit", "--rebuild"])?;
            let dir_raw = flags
                .get("--flake-dir")
                .ok_or_else(|| "update-flake requires --flake-dir <dir>".to_string())?;
            let flake_dir = validate_priv_flake_dir(dir_raw)?;
            let do_commit = flags.has("--commit");
            let do_rebuild = flags.has("--rebuild");
            let _lock = FileLock::acquire_strict(Path::new(CANONICAL_LOCK_PATH), true)?;

            if flake_dir.join("flake.lock").exists() {
                backup_flake_lock_direct(&flake_dir, 5)?;
            }

            let mut upd_cmd = Command::new("nix");
            upd_cmd
                .args([
                    "--extra-experimental-features",
                    "nix-command flakes",
                    "flake",
                    "update",
                    "--flake",
                ])
                .arg(&flake_dir);
            run_checked_command(&mut upd_cmd, "nix flake update")?;

            if do_commit && flake_dir.join(".git").exists() {
                let safe_cfg = format!("safe.directory={}", flake_dir.display());
                let st_out = Command::new("git")
                    .args(["-c", &safe_cfg, "-C"])
                    .arg(&flake_dir)
                    .args(["status", "--porcelain", "--", "flake.lock"])
                    .output()
                    .map_err(|e| format!("failed to inspect git status for flake.lock: {}", e))?;
                if !st_out.status.success() {
                    return Err(format!(
                        "git status --porcelain -- flake.lock failed: {}",
                        String::from_utf8_lossy(&st_out.stderr).trim()
                    ));
                }
                if !st_out.stdout.is_empty() {
                    let mut add_cmd = Command::new("git");
                    add_cmd.args(["-c", &safe_cfg, "-C"]).arg(&flake_dir).args([
                        "add",
                        "--",
                        "flake.lock",
                    ]);
                    run_checked_command(&mut add_cmd, "git add flake.lock")?;

                    let has_name = Command::new("git")
                        .args(["-c", &safe_cfg, "-C"])
                        .arg(&flake_dir)
                        .args(["config", "--get", "user.name"])
                        .output()
                        .map(|o| o.status.success() && !o.stdout.is_empty())
                        .unwrap_or(false);
                    let has_email = Command::new("git")
                        .args(["-c", &safe_cfg, "-C"])
                        .arg(&flake_dir)
                        .args(["config", "--get", "user.email"])
                        .output()
                        .map(|o| o.status.success() && !o.stdout.is_empty())
                        .unwrap_or(false);

                    let mut commit_cmd = Command::new("git");
                    commit_cmd.args(["-c", &safe_cfg]);
                    if !has_name {
                        commit_cmd.args(["-c", "user.name=StrataOS"]);
                    }
                    if !has_email {
                        commit_cmd.args(["-c", "user.email=strata@localhost"]);
                    }
                    commit_cmd.arg("-C").arg(&flake_dir).args([
                        "commit",
                        "--only",
                        "-m",
                        "chore(flake): update flake.lock",
                        "--",
                        "flake.lock",
                    ]);
                    run_checked_command(&mut commit_cmd, "git commit flake.lock")?;
                }
            }

            if do_rebuild {
                let _fwupd_guard = FwupdRefreshSwitchGuard::enter_for_action("switch");
                let flake_ref = format!("path:{}#strata", flake_dir.display());
                let mut rb_cmd = Command::new("nixos-rebuild");
                rb_cmd.args(["switch", "--flake", &flake_ref]);
                run_checked_command(&mut rb_cmd, "nixos-rebuild switch")?;
            }
            Ok(())
        }
        "snapshot-create" => {
            let flags = parse_flags(args, &["--label"], &[])?;
            let label = validate_priv_snapshot_token(
                flags.get("--label").unwrap_or("manual"),
                "snapshot label",
            )?;
            let _lock = FileLock::acquire_strict(Path::new(CANONICAL_LOCK_PATH), true)?;
            let snap_dir = ensure_snapshots_dir_priv()?;
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let mut dest = snap_dir.join(format!("{}-{}", label, ts));
            if fs::symlink_metadata(&dest).is_ok() {
                let mut chosen = None;
                for suffix in 1..=99u32 {
                    let cand = snap_dir.join(format!("{}-{}-{}", label, ts, suffix));
                    if fs::symlink_metadata(&cand).is_err() {
                        chosen = Some(cand);
                        break;
                    }
                }
                dest = chosen.ok_or_else(|| {
                    format!(
                        "snapshot name collision at {} (wait 1s or choose a different label)",
                        dest.display()
                    )
                })?;
            }
            let mut cmd = Command::new("btrfs");
            cmd.args(["subvolume", "snapshot", "-r", "--", "/persist"])
                .arg(&dest);
            run_checked_command(&mut cmd, "btrfs subvolume snapshot")?;
            println!("Created read-only Btrfs snapshot {}", dest.display());
            Ok(())
        }
        "snapshot-prune" => {
            let flags = parse_flags(args, &["--keep"], &[])?;
            let keep_str = flags
                .get("--keep")
                .ok_or_else(|| "snapshot-prune requires --keep <N>".to_string())?;
            let keep: usize = keep_str
                .parse()
                .map_err(|_| format!("invalid --keep count '{}'", keep_str))?;
            let _lock = FileLock::acquire_strict(Path::new(CANONICAL_LOCK_PATH), true)?;
            let snap_dir = ensure_snapshots_dir_priv()?;
            let entries = fs::read_dir(&snap_dir)
                .map_err(|e| format!("failed to list {}: {}", snap_dir.display(), e))?;
            let mut snaps: Vec<(SystemTime, String, PathBuf)> = entries
                .filter_map(|e| e.ok())
                .filter(|e| {
                    e.file_type()
                        .map(|t| t.is_dir() && !t.is_symlink())
                        .unwrap_or(false)
                })
                .filter_map(|e| {
                    let path = e.path();
                    let name = e.file_name().into_string().ok()?;
                    let mtime = fs::symlink_metadata(&path)
                        .and_then(|m| m.modified())
                        .unwrap_or(UNIX_EPOCH);
                    Some((mtime, name, path))
                })
                .collect();
            snaps.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            if snaps.len() <= keep {
                println!(
                    "Snapshot count ({}) is already within retention limit ({}).",
                    snaps.len(),
                    keep
                );
                return Ok(());
            }
            let mut deleted = Vec::new();
            for (_, name, path) in &snaps[..snaps.len() - keep] {
                let mut cmd = Command::new("btrfs");
                cmd.args(["subvolume", "delete", "--"]).arg(path);
                run_checked_command(&mut cmd, &format!("btrfs subvolume delete {}", name))?;
                deleted.push(name.clone());
            }
            println!(
                "Pruned {} snapshot(s): {}",
                deleted.len(),
                deleted.join(", ")
            );
            Ok(())
        }
        "snapshot-restore" => {
            let flags = parse_flags(args, &["--name", "--rel-path"], &[])?;
            let name_raw = flags
                .get("--name")
                .ok_or_else(|| "snapshot-restore requires --name <snapshot>".to_string())?;
            let rel_raw = flags
                .get("--rel-path")
                .ok_or_else(|| "snapshot-restore requires --rel-path <path>".to_string())?;
            let name = validate_priv_snapshot_token(name_raw, "snapshot name")?;
            let rel = validate_priv_rel_persist_path(rel_raw)?;
            let _lock = FileLock::acquire_strict(Path::new(CANONICAL_LOCK_PATH), true)?;
            let persist_root = Path::new("/persist");
            let snap_path = ensure_snapshots_dir_priv()?.join(&name);
            let snap_is_dir = fs::symlink_metadata(&snap_path)
                .map(|m| m.file_type().is_dir() && !m.file_type().is_symlink())
                .unwrap_or(false);
            if !snap_is_dir {
                return Err(format!("snapshot '{}' does not exist", snap_path.display()));
            }
            ensure_no_symlink_components(&snap_path, &rel)?;
            ensure_no_symlink_components(persist_root, &rel)?;
            let src = snap_path.join(&rel);
            let dst = persist_root.join(&rel);
            if fs::symlink_metadata(&src).is_err() {
                return Err(format!(
                    "source path '{}' does not exist inside snapshot '{}'",
                    src.display(),
                    name
                ));
            }
            ensure_subtree_has_no_symlinks(&dst)?;
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!(
                        "failed to create parent directory {}: {}",
                        parent.display(),
                        e
                    )
                })?;
            }
            let mut cmd = Command::new("cp");
            cmd.args(["-a", "-T", "--remove-destination", "--reflink=auto", "--"])
                .arg(&src)
                .arg(&dst);
            run_checked_command(&mut cmd, "cp -a -T --remove-destination --reflink=auto")?;
            println!("Restored {} from snapshot '{}'", dst.display(), name);
            Ok(())
        }
        "exec-install" | "exec-repair" => {
            let flags = parse_flags(args, &["--flake-dir", "--target-root"], &[])?;
            let flake_raw = flags
                .get("--flake-dir")
                .ok_or_else(|| format!("{} requires --flake-dir <dir>", op))?;
            let target_raw = flags
                .get("--target-root")
                .ok_or_else(|| format!("{} requires --target-root <path>", op))?;
            let flake_dir = validate_priv_installer_flake_dir(flake_raw)?;
            let target_root = validate_priv_target_root(target_raw)?;
            if op == "exec-install" && target_root != Path::new("/mnt") {
                return Err(format!(
                    "live Disko installation requires target root '/mnt' (got '{}')",
                    target_root.display()
                ));
            }
            let _lock = FileLock::acquire_strict(Path::new(CANONICAL_LOCK_PATH), true)?;
            let cfg = AppConfig::resolve(&ConfigOverrides {
                flake_dir: Some(flake_dir),
                ..Default::default()
            })?;

            let mut emit = |ev: ProgressEvent| {
                let frame = encode_ipc_message(&IpcMessage::Progress {
                    percent: ev.percent,
                    phase: ev.phase,
                    detail: ev.detail,
                    log_line: ev.log_line,
                });
                println!("{}", frame);
                let _ = io::stdout().flush();
            };

            let res = if op == "exec-install" {
                let buf = read_bounded_stdin(MAX_PRIV_MANIFEST_BYTES, "install plan")?;
                let raw = std::str::from_utf8(&buf)
                    .map_err(|_| "install plan payload must be valid UTF-8 JSON".to_string())?;
                match JsonValue::parse(raw) {
                    Ok(doc) => execute_install_pipeline(&cfg, &doc, &target_root, &mut emit),
                    Err(e) => Err(format!("invalid install plan JSON: {}", e)),
                }
            } else {
                execute_repair_pipeline(&cfg, &target_root, &mut emit)
            };

            match res {
                Ok(msg) => {
                    println!("{}", encode_ipc_message(&IpcMessage::Ok { message: msg }));
                    let _ = io::stdout().flush();
                    Ok(())
                }
                Err(err) => {
                    println!(
                        "{}",
                        encode_ipc_message(&IpcMessage::Err {
                            message: err.clone()
                        })
                    );
                    let _ = io::stdout().flush();
                    Err(err)
                }
            }
        }
        other => Err(format!("unknown privileged operation '{}'", other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_priv_op_security_boundaries() {
        assert!(validate_priv_manifest_target("/persist/etc/nixos/manifest.json").is_ok());
        assert!(validate_priv_manifest_target("/etc/nixos/manifest.json").is_ok());
        assert!(validate_priv_manifest_target("/etc/shadow").is_err());
        assert!(validate_priv_manifest_target("/persist/etc/nixos/../../etc/shadow").is_err());
        assert!(validate_priv_manifest_target("manifest.json").is_err());

        assert!(validate_priv_lock_path("/run/lock/strata.lock").is_ok());
        assert!(validate_priv_lock_path("/etc/cron.d/pwn").is_err());

        assert!(validate_priv_secret_path("/persist/secrets/alice.passwd").is_ok());
        assert!(validate_priv_secret_path("/persist/secrets/root.passwd").is_err());
        assert!(validate_priv_secret_path("/etc/shadow").is_err());
        assert!(validate_priv_secret_path("/persist/secrets/../etc/shadow").is_err());
        assert!(validate_priv_secret_path("/persist/secrets/alice.txt").is_err());

        assert!(validate_priv_mkdir_path("/persist/.snapshots").is_ok());
        assert!(validate_priv_mkdir_path("/etc/evil").is_err());

        assert!(validate_priv_chmod("/persist/secrets", 0o700).is_ok());
        assert!(validate_priv_chmod("/persist/secrets", 0o750).is_err());
        assert!(validate_priv_chmod("/persist/secrets/alice.passwd", 0o600).is_ok());
        assert!(validate_priv_chmod("/persist/secrets/alice.passwd", 0o4755).is_err());
        assert!(validate_priv_chmod("/bin/sh", 0o4755).is_err());
        assert!(validate_priv_chmod("/etc/shadow", 0o644).is_err());
        assert!(validate_priv_chmod("/persist/secrets/root.passwd", 0o600).is_err());

        assert!(validate_priv_flake_dir("/persist/etc/nixos").is_ok());
        assert!(validate_priv_flake_dir("/tmp/evil").is_err());

        assert!(validate_priv_manifest_payload(b"not json").is_err());
        assert!(validate_priv_manifest_payload(b"{\"username\":\"root\"}").is_err());
        assert_eq!(
            validate_priv_secret_payload(b"$y$j9T$salt$hash\n").unwrap(),
            "$y$j9T$salt$hash\n"
        );
        assert_eq!(
            validate_priv_secret_payload(b"  $6$rounds=500000$saltsalt$0123456789abcdef\n")
                .unwrap(),
            "$6$rounds=500000$saltsalt$0123456789abcdef\n"
        );
        assert!(validate_priv_secret_payload(b"$y$j9T$strataSalt$0123456789abcdef\n").is_err());
        assert!(validate_priv_secret_payload(b"plaintext-not-hash\n").is_err());
        assert!(validate_priv_secret_payload(b"$y$line1\n$y$line2\n").is_err());
    }

    #[test]
    fn test_strict_flag_parser_and_extended_op_validators() {
        let ok = parse_flags(
            &["--flake-dir".into(), "/etc/nixos".into(), "--commit".into()],
            &["--flake-dir"],
            &["--commit", "--rebuild"],
        )
        .unwrap();
        assert_eq!(ok.get("--flake-dir"), Some("/etc/nixos"));
        assert!(ok.has("--commit"));
        assert!(!ok.has("--rebuild"));

        // Reject unknown flags, duplicates, missing values, stray args
        assert!(parse_flags(&["--evil".into()], &["--flake-dir"], &[]).is_err());
        assert!(parse_flags(&["--flake-dir".into()], &["--flake-dir"], &[]).is_err());
        assert!(parse_flags(
            &[
                "--flake-dir".into(),
                "/etc/nixos".into(),
                "--flake-dir".into(),
                "/persist/etc/nixos".into()
            ],
            &["--flake-dir"],
            &[]
        )
        .is_err());
        assert!(parse_flags(&["stray".into()], &[], &["--commit"]).is_err());

        // Compound operation validators
        assert!(validate_priv_action("switch").is_ok());
        assert!(validate_priv_action("boot").is_ok());
        assert!(validate_priv_action("test;reboot").is_err());
        assert!(validate_priv_store_path("/etc/passwd").is_err());
        assert!(validate_priv_store_path("/nix/store/nonexistent-closure").is_err());

        assert_eq!(validate_priv_delete_arg("+5").unwrap(), "+5");
        assert_eq!(validate_priv_delete_arg("old").unwrap(), "old");
        assert_eq!(validate_priv_delete_arg("14d").unwrap(), "14d");
        assert!(validate_priv_delete_arg("+0").is_err());
        assert!(validate_priv_delete_arg("all").is_err());

        assert!(validate_priv_snapshot_token("pre-upgrade_01", "label").is_ok());
        assert!(validate_priv_snapshot_token("../evil", "label").is_err());
        assert!(validate_priv_rel_persist_path("homes/alice/.config").is_ok());
        assert!(validate_priv_rel_persist_path("../etc/shadow").is_err());
        assert!(validate_priv_rel_persist_path(".snapshots").is_err());
        assert!(validate_priv_rel_persist_path(".snapshots/snap1").is_err());

        assert!(validate_priv_target_root("/mnt").is_ok());
        assert!(validate_priv_target_root("/mnt/target").is_ok());
        assert!(validate_priv_target_root("/").is_err());
        assert!(validate_priv_target_root("/etc").is_err());
        assert!(validate_priv_target_root("/usr").is_err());
        assert!(validate_priv_target_root("/var").is_err());
        assert!(validate_priv_target_root("/home").is_err());
        assert!(validate_priv_target_root("/boot").is_err());
        assert!(validate_priv_target_root("/mnt2").is_err());
        assert!(validate_priv_target_root("/nix").is_err());
        assert!(validate_priv_target_root("/persist").is_err());
    }

    #[test]
    fn test_installer_flake_dir_symlink_and_subtree_symlink_guards() {
        let dir = env::temp_dir().join(format!("strata-priv-helper-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let real_flake = dir.join("store-flake");
        let link_flake = dir.join("etc-strata-flake");
        let bad_flake_dir = dir.join("symlinked-flake-nix");
        fs::create_dir_all(&real_flake).unwrap();
        fs::create_dir_all(&bad_flake_dir).unwrap();
        fs::write(real_flake.join("flake.nix"), "{ }\n").unwrap();
        std::os::unix::fs::symlink(&real_flake, &link_flake).unwrap();
        std::os::unix::fs::symlink(
            real_flake.join("flake.nix"),
            bad_flake_dir.join("flake.nix"),
        )
        .unwrap();

        let resolved =
            validate_priv_installer_flake_dir(&link_flake.display().to_string()).unwrap();
        assert_eq!(resolved, fs::canonicalize(&real_flake).unwrap());
        assert!(validate_priv_installer_flake_dir(&bad_flake_dir.display().to_string()).is_err());
        assert!(validate_priv_installer_flake_dir("relative/flake").is_err());
        assert!(validate_priv_installer_flake_dir(&format!(
            "{}/../store-flake",
            link_flake.display()
        ))
        .is_err());

        let dst_tree = dir.join("dst-tree/nested");
        fs::create_dir_all(&dst_tree).unwrap();
        fs::write(dst_tree.join("ok.txt"), "ok").unwrap();
        assert!(ensure_subtree_has_no_symlinks(&dir.join("dst-tree")).is_ok());
        std::os::unix::fs::symlink("/etc/passwd", dst_tree.join("evil-link")).unwrap();
        assert!(ensure_subtree_has_no_symlinks(&dir.join("dst-tree")).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cas_expected_hash_detects_concurrent_edit() {
        let p = env::temp_dir().join(format!("strata-cas-test-{}.json", std::process::id()));
        fs::write(&p, b"{\"a\":1}\n").unwrap();
        let h1 = sha256_hex(b"{\"a\":1}\n");
        assert!(verify_expected_hash(&p, &h1).is_ok());
        fs::write(&p, b"{\"a\":2}\n").unwrap();
        assert!(verify_expected_hash(&p, &h1).is_err());
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn test_format_checked_command_error_switch_status_4() {
        use std::os::unix::process::ExitStatusExt;
        let status4 = std::process::ExitStatus::from_raw(4 << 8);
        let status1 = std::process::ExitStatus::from_raw(1 << 8);

        let msg_switch = format_checked_command_error("switch-to-configuration", status4);
        assert!(msg_switch.contains("status 4"));
        assert!(msg_switch.contains("new generation was activated"));

        let msg_rb = format_checked_command_error("nixos-rebuild", status4);
        assert!(msg_rb.contains("new generation was activated"));

        let msg_other = format_checked_command_error("nix-env --set", status4);
        assert!(!msg_other.contains("new generation was activated"));

        let msg_s1 = format_checked_command_error("switch-to-configuration", status1);
        assert!(!msg_s1.contains("new generation was activated"));
    }
}
