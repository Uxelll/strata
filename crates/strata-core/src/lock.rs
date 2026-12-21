//! Advisory `flock` Concurrency Locks, SHA-256 CAS Hashing, Atomic I/O,
//! and Privilege Escalation Helpers (shared by `strata-core`, `strata-priv-helper`, `strata-desktop`).

use rustix::fs::{flock, Access, FlockOperation, OFlags};
use sha2::{Digest, Sha256};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

/// Architecture-portable `O_NOFOLLOW` open flag from kernel/libc ABI via `rustix`.
pub const O_NOFOLLOW_FLAG: i32 = OFlags::NOFOLLOW.bits() as i32;

pub fn is_root() -> bool {
    rustix::process::geteuid().is_root()
}

pub fn is_permission_denied(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::PermissionDenied || err.raw_os_error() == Some(13)
}

pub fn is_writable_path(path: &Path) -> bool {
    if is_root() {
        return true;
    }
    rustix::fs::access(path, Access::WRITE_OK).is_ok()
}

/// SHA-256 hex digest for compare-and-swap manifest writes (backed by audited RustCrypto `sha2`).
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{:02x}", byte);
    }
    out
}

fn find_in_path(bin: &str) -> Option<String> {
    if Path::new(bin).is_absolute() && Path::new(bin).exists() {
        return Some(bin.to_string());
    }
    if let Ok(path_var) = env::var("PATH") {
        for dir in path_var.split(':') {
            if dir.is_empty() {
                continue;
            }
            let cand = Path::new(dir).join(bin);
            if cand.exists() {
                return Some(cand.display().to_string());
            }
        }
    }
    None
}

/// Returns true if non-interactive passwordless `sudo` is available (e.g. NixOS LiveCD `nixos` user).
pub fn can_passwordless_sudo() -> bool {
    if is_root() {
        return true;
    }
    let Some(sudo_bin) = find_in_path("/run/wrappers/bin/sudo").or_else(|| find_in_path("sudo"))
    else {
        return false;
    };
    Command::new(sudo_bin)
        .args(["-n", "true"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Returns true if a setuid `pkexec` binary is available for graphical PolicyKit elevation.
pub fn has_pkexec() -> bool {
    find_in_path("/run/wrappers/bin/pkexec")
        .or_else(|| find_in_path("pkexec"))
        .filter(|p| {
            fs::metadata(p)
                .map(|m| m.permissions().mode() & 0o4000 != 0)
                .unwrap_or(false)
        })
        .is_some()
}

/// Builds a privileged `Command` optimized for the LiveCD installer backend:
/// runs directly if already root, uses passwordless `sudo -n` (instant on NixOS LiveCD),
/// or falls back to graphical `pkexec`.
pub fn installer_privileged_command(program: &str) -> Command {
    if is_root() {
        return Command::new(program);
    }
    if let Ok(wrapper) = env::var("STRATA_PRIV_WRAPPER") {
        if !wrapper.trim().is_empty() {
            let mut cmd = Command::new(wrapper.trim());
            cmd.arg(program);
            return cmd;
        }
    }
    if can_passwordless_sudo() {
        let sudo_bin = find_in_path("/run/wrappers/bin/sudo")
            .or_else(|| find_in_path("sudo"))
            .unwrap_or_else(|| "sudo".to_string());
        let mut cmd = Command::new(sudo_bin);
        cmd.args(["-n", program]);
        return cmd;
    }
    privileged_command(program)
}

/// Builds a `Command` that executes `program` with root privileges when required.
pub fn privileged_command(program: &str) -> Command {
    if is_root() {
        return Command::new(program);
    }
    if let Ok(wrapper) = env::var("STRATA_PRIV_WRAPPER") {
        if !wrapper.trim().is_empty() {
            let mut cmd = Command::new(wrapper.trim());
            cmd.arg(program);
            return cmd;
        }
    }
    let has_display = env::var_os("WAYLAND_DISPLAY").is_some() || env::var_os("DISPLAY").is_some();
    if has_display {
        if let Some(pkexec) = find_in_path("/run/wrappers/bin/pkexec")
            .or_else(|| find_in_path("pkexec"))
            .filter(|p| {
                fs::metadata(p)
                    .map(|m| m.permissions().mode() & 0o4000 != 0)
                    .unwrap_or(false)
            })
        {
            let mut cmd = Command::new(pkexec);
            cmd.arg(program);
            return cmd;
        }
    }
    let mut cmd = Command::new("sudo");
    cmd.args(["-n", program]);
    cmd
}

fn user_fallback_lock_path() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_RUNTIME_DIR") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("strata.lock");
        }
    }
    let uid = rustix::process::getuid().as_raw();
    env::temp_dir().join(format!("strata-user-{}.lock", uid))
}

pub struct FileLock {
    _file: File,
    fallback: bool,
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = flock(&self._file, FlockOperation::Unlock);
    }
}

impl FileLock {
    pub fn is_fallback(&self) -> bool {
        self.fallback
    }

    /// Strict lock acquisition without fallback (used by `strata-priv-helper` and direct mutations).
    pub fn acquire_strict(path: &Path, non_blocking: bool) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .custom_flags(O_NOFOLLOW_FLAG)
            .open(path)
            .map_err(|e| format!("failed to open lock file {}: {}", path.display(), e))?;
        let op = if non_blocking {
            FlockOperation::NonBlockingLockExclusive
        } else {
            FlockOperation::LockExclusive
        };
        if flock(&file, op).is_err() {
            return Err(format!(
                "another Strata operation holds the lock on {}",
                path.display()
            ));
        }
        Ok(Self {
            _file: file,
            fallback: false,
        })
    }

    /// Acquires `path`, falling back to a per-user runtime lock only when unprivileged
    /// callers cannot open `/run/lock/strata.lock`. System manifest writes never rely on
    /// this fallback alone—they enforce compare-and-swap under `acquire_strict` in `strata-priv-helper`.
    pub fn acquire(path: &Path, non_blocking: bool) -> Result<Self, String> {
        let open_lock = |p: &Path| -> io::Result<File> {
            if let Some(parent) = p.parent() {
                let _ = fs::create_dir_all(parent);
            }
            OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .custom_flags(O_NOFOLLOW_FLAG)
                .open(p)
        };

        let (file, effective_path, fallback) = match open_lock(path) {
            Ok(f) => (f, path.to_path_buf(), false),
            Err(e) if !is_root() && is_permission_denied(&e) => {
                let fb = user_fallback_lock_path();
                let f = open_lock(&fb).map_err(|fb_err| {
                    format!(
                        "failed to open lock file {} (and fallback {}): {}",
                        path.display(),
                        fb.display(),
                        fb_err
                    )
                })?;
                (f, fb, true)
            }
            Err(e) => {
                return Err(format!(
                    "failed to open lock file {}: {}",
                    path.display(),
                    e
                ));
            }
        };

        let op = if non_blocking {
            FlockOperation::NonBlockingLockExclusive
        } else {
            FlockOperation::LockExclusive
        };
        if flock(&file, op).is_err() {
            return Err(format!(
                "another Strata operation holds the lock on {}",
                effective_path.display()
            ));
        }
        Ok(Self {
            _file: file,
            fallback,
        })
    }
}

/// Resolves the standalone non-GUI `strata-priv-helper` binary matching `org.strataos.desktop.policy`.
pub fn priv_helper_binary() -> Result<String, String> {
    if let Ok(explicit) = env::var("STRATA_PRIV_HELPER_BIN") {
        if !explicit.trim().is_empty() && Path::new(explicit.trim()).exists() {
            return Ok(explicit.trim().to_string());
        }
    }
    let sys_helper = Path::new("/run/current-system/sw/bin/strata-priv-helper");
    if sys_helper.exists() {
        return Ok(sys_helper.display().to_string());
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(sibling) = exe.parent().map(|d| d.join("strata-priv-helper")) {
            if sibling.exists() {
                return Ok(sibling.display().to_string());
            }
        }
    }
    if let Some(baked) = option_env!("STRATA_PRIV_HELPER_BIN") {
        if !baked.trim().is_empty() && Path::new(baked.trim()).exists() {
            return Ok(baked.trim().to_string());
        }
    }
    if let Some(in_path) = find_in_path("strata-priv-helper") {
        return Ok(in_path);
    }
    Err("failed to locate standalone strata-priv-helper binary".into())
}

/// Builds an elevated `Command` targeting the standalone zero-GUI `strata-priv-helper`.
pub fn priv_helper_command(
    installer_mode: bool,
    op: &str,
    args: &[&str],
) -> Result<Command, String> {
    let bin = priv_helper_binary()?;
    let mut cmd = if installer_mode {
        installer_privileged_command(&bin)
    } else {
        privileged_command(&bin)
    };
    cmd.arg(op);
    cmd.args(args);
    Ok(cmd)
}

/// Runs a scoped privileged operation via `strata-priv-helper <op> <args...>`.
pub fn run_priv_op(op: &str, args: &[&str], stdin_data: Option<&[u8]>) -> Result<String, String> {
    let mut cmd = priv_helper_command(false, op, args)?;
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to launch privileged helper for '{}': {}", op, e))?;

    let mut write_err: Option<io::Error> = None;
    if let Some(data) = stdin_data {
        if let Some(mut stdin) = child.stdin.take() {
            if let Err(e) = stdin.write_all(data) {
                if e.kind() != io::ErrorKind::BrokenPipe {
                    write_err = Some(e);
                }
            }
        }
    }

    let out = child
        .wait_with_output()
        .map_err(|e| format!("failed to wait for privileged helper '{}': {}", op, e))?;
    if out.status.success() {
        if let Some(e) = write_err {
            return Err(format!("failed to write to privileged helper stdin: {}", e));
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let detail = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else if let Some(e) = write_err {
            format!("exit status {} ({})", out.status, e)
        } else {
            format!("exit status {}", out.status)
        };
        Err(detail)
    }
}

pub fn ensure_dir_exists(path: &Path) -> Result<(), String> {
    match fs::create_dir_all(path) {
        Ok(()) => Ok(()),
        Err(e) if !is_root() && is_permission_denied(&e) => {
            let p = path.display().to_string();
            run_priv_op("mkdir", &["--path", &p], None).map(|_| ())
        }
        Err(e) => Err(format!("failed to create {}: {}", path.display(), e)),
    }
}

pub fn ensure_permissions(path: &Path, mode: u32) -> Result<(), String> {
    match fs::set_permissions(path, fs::Permissions::from_mode(mode)) {
        Ok(()) => Ok(()),
        Err(e) if !is_root() && is_permission_denied(&e) => {
            let mode_str = format!("{:o}", mode);
            let p = path.display().to_string();
            run_priv_op("chmod", &["--mode", &mode_str, "--path", &p], None).map(|_| ())
        }
        Err(e) => Err(format!(
            "failed to chmod {:04o} {}: {}",
            mode,
            path.display(),
            e
        )),
    }
}

/// Atomically writes a private file with mode `0600` from creation (refusing symlinks on
/// both the target and its parent directory) WITHOUT modifying permissions of an existing
/// parent directory (safe for `/tmp`, `~/Documents`, `~/.local/state/...`).
pub fn write_private_file_atomic(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "refusing to write private file through symlink {}",
                    path.display()
                ),
            ));
        }
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            if !parent.exists() {
                fs::create_dir_all(parent)?;
            } else {
                let pmeta = fs::symlink_metadata(parent)?;
                if pmeta.file_type().is_symlink() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!(
                            "refusing to write private file under symlinked directory {}",
                            parent.display()
                        ),
                    ));
                }
            }
        }
    }

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("private");
    let tmp = path.with_file_name(format!(".{}.{}.{}.tmp", fname, std::process::id(), nanos));

    publish_staged(&tmp, path, 0o600, |f| {
        f.write_all(content)?;
        f.set_permissions(fs::Permissions::from_mode(0o600))
    })
}

pub(crate) fn publish_staged(
    tmp: &Path,
    path: &Path,
    mode: u32,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    // A failed exclusive create gives us no ownership of the staging path.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(tmp)?;
    let result = write(&mut file)
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

/// Atomically writes a secret file with mode `0600` from creation (refusing symlinks)
/// and enforces strict `0700` permissions on the dedicated secrets parent directory.
pub fn write_secret_file_direct(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)?;
            fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
        } else {
            let pmeta = fs::symlink_metadata(parent)?;
            if pmeta.file_type().is_symlink() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "refusing to write secret under symlinked directory {}",
                        parent.display()
                    ),
                ));
            }
            if (pmeta.permissions().mode() & 0o077) != 0 {
                fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
            }
        }
    }
    write_private_file_atomic(path, content)
}

/// Ensures no intermediate or leaf path component under `base` resolved along `rel` is a symlink.
pub fn ensure_no_symlink_components(base: &Path, rel: &Path) -> Result<(), String> {
    let mut cur = base.to_path_buf();
    for comp in rel.components() {
        let Component::Normal(seg) = comp else {
            return Err("path must contain only normal path segments".into());
        };
        cur.push(seg);
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            if meta.file_type().is_symlink() {
                return Err(format!(
                    "refusing to traverse or overwrite symlink '{}'",
                    cur.display()
                ));
            }
        }
    }
    Ok(())
}

/// Recursively verifies that `root` and all descendants contain no symbolic links.
pub fn ensure_subtree_has_no_symlinks(root: &Path) -> Result<(), String> {
    let meta = match fs::symlink_metadata(root) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(format!(
                "failed to inspect destination '{}' for symlinks: {}",
                root.display(),
                e
            ))
        }
    };
    if meta.file_type().is_symlink() {
        return Err(format!(
            "refusing to traverse or overwrite symlink '{}'",
            root.display()
        ));
    }
    if meta.file_type().is_dir() {
        let entries = fs::read_dir(root)
            .map_err(|e| format!("failed to scan directory '{}': {}", root.display(), e))?;
        for entry in entries {
            let entry = entry
                .map_err(|e| format!("failed to read entry in '{}': {}", root.display(), e))?;
            ensure_subtree_has_no_symlinks(&entry.path())?;
        }
    }
    Ok(())
}

/// Returns a collision-free snapshot path under `snap_dir` for `label` and Unix timestamp `ts`.
pub fn unique_snapshot_path(snap_dir: &Path, label: &str, ts: u64) -> Result<PathBuf, String> {
    let dest = snap_dir.join(format!("{label}-{ts}"));
    if fs::symlink_metadata(&dest).is_err() {
        return Ok(dest);
    }
    for suffix in 1..=99u32 {
        let cand = snap_dir.join(format!("{label}-{ts}-{suffix}"));
        if fs::symlink_metadata(&cand).is_err() {
            return Ok(cand);
        }
    }
    Err(format!(
        "snapshot name collision at {} (wait 1s or choose a different label)",
        dest.display()
    ))
}

/// Formats a Unix epoch timestamp (seconds) as `YYYY-MM-DD HH:MM UTC` using Howard Hinnant's
/// civil-from-days algorithm with zero external dependencies.
pub fn format_unix_timestamp_utc(secs: u64) -> String {
    if secs == 0 {
        return "unknown".into();
    }
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };

    format!("{:04}-{:02}-{:02} {:02}:{:02} UTC", year, m, d, hour, min)
}

fn resolve_systemctl_bin() -> Option<String> {
    let sys = Path::new("/run/current-system/sw/bin/systemctl");
    if sys.exists() {
        return Some(sys.display().to_string());
    }
    find_in_path("systemctl")
}

/// Best-effort RAII guard that pauses `fwupd-refresh.timer` and stops/clears
/// `fwupd-refresh.service` across live NixOS generation switches (`switch` / `rollback`).
///
/// Upstream `fwupd-refresh.timer` is not stopped by `switch-to-configuration` prior to
/// `daemon-reload`. If it fires (or an in-flight `fwupd-refresh.service` is running) while
/// `fwupd.service` is upgraded across versions (e.g. `2.1.9` -> `2.1.10`), the older
/// `fwupdmgr` client exits with `Unsupported daemon version ...`, leaving
/// `fwupd-refresh.service` failed and causing `switch-to-configuration` to exit with status 4.
pub struct FwupdRefreshSwitchGuard {
    systemctl: Option<String>,
    restart_timer: bool,
}

impl FwupdRefreshSwitchGuard {
    /// Enters the guard for live system switches (`action == "switch"`) when running as root.
    pub fn enter_for_action(action: &str) -> Self {
        if action != "switch" || !is_root() {
            return Self {
                systemctl: None,
                restart_timer: false,
            };
        }
        let Some(systemctl) = resolve_systemctl_bin() else {
            return Self {
                systemctl: None,
                restart_timer: false,
            };
        };
        Self::enter_with_bin(systemctl)
    }

    fn enter_with_bin(systemctl: String) -> Self {
        let timer_was_active = Command::new(&systemctl)
            .args(["is-active", "--quiet", "fwupd-refresh.timer"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());

        if timer_was_active {
            let _ = Command::new(&systemctl)
                .args(["stop", "fwupd-refresh.timer"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }

        // `fwupd-refresh.service` is Type=oneshot, so while executing its ActiveState is
        // `activating` (where `systemctl is-active` returns 3). Query ActiveState directly.
        let service_state = Command::new(&systemctl)
            .args([
                "show",
                "-p",
                "ActiveState",
                "--value",
                "fwupd-refresh.service",
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();

        if matches!(
            service_state.as_str(),
            "active" | "activating" | "reloading"
        ) {
            let _ = Command::new(&systemctl)
                .args(["stop", "fwupd-refresh.service"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }

        let service_failed = service_state == "failed"
            || Command::new(&systemctl)
                .args(["is-failed", "--quiet", "fwupd-refresh.service"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
        if service_failed {
            let _ = Command::new(&systemctl)
                .args(["reset-failed", "fwupd-refresh.service"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }

        Self {
            systemctl: Some(systemctl),
            restart_timer: timer_was_active,
        }
    }
}

impl Drop for FwupdRefreshSwitchGuard {
    fn drop(&mut self) {
        if !self.restart_timer {
            return;
        }
        let Some(ref systemctl) = self.systemctl else {
            return;
        };
        let still_enabled = Command::new(systemctl)
            .args(["is-enabled", "--quiet", "fwupd-refresh.timer"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if still_enabled {
            let _ = Command::new(systemctl)
                .args(["start", "fwupd-refresh.timer"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_write_preserves_foreign_file_and_recovers() {
        let dir = env::temp_dir().join(format!("strata-stage-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let target = dir.join("target");
        let tmp = dir.join("stage");
        fs::write(&target, b"old").unwrap();
        fs::write(&tmp, b"other").unwrap();
        let publish = || publish_staged(&tmp, &target, 0o600, |f| f.write_all(b"new"));
        assert_eq!(publish().unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&tmp).unwrap(), b"other");
        assert_eq!(fs::read(&target).unwrap(), b"old");
        fs::remove_file(&tmp).unwrap();
        assert!(publish_staged(&tmp, &target, 0o600, |f| {
            f.write_all(b"partial")?;
            Err(io::Error::other("interrupted"))
        })
        .is_err());
        assert!(!tmp.exists());
        assert_eq!(fs::read(&target).unwrap(), b"old");
        publish().unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert!(!tmp.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn test_sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn test_file_lock_acquire_and_drop() {
        let p = env::temp_dir().join(format!("strata-core-lock-test-{}.lock", std::process::id()));
        {
            let _l1 = FileLock::acquire_strict(&p, true).expect("first lock succeeds");
            assert!(
                FileLock::acquire_strict(&p, true).is_err(),
                "second non-blocking lock must fail"
            );
        }
        let _l2 = FileLock::acquire_strict(&p, true).expect("lock succeeds after drop");
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn test_write_secret_file_direct_atomic_and_rejects_symlink() {
        let dir = env::temp_dir().join(format!("strata-core-secret-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let secrets = dir.join("secrets");
        let target = secrets.join("alice.passwd");
        write_secret_file_direct(&target, b"$y$j9T$salt$hash\n").unwrap();

        assert_eq!(
            fs::metadata(&secrets).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let link = secrets.join("link.passwd");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(write_secret_file_direct(&link, b"$y$j9T$salt$hash2\n").is_err());

        // write_private_file_atomic preserves existing parent dir permissions (e.g. 0755)
        let shared_dir = dir.join("shared");
        fs::create_dir_all(&shared_dir).unwrap();
        fs::set_permissions(&shared_dir, fs::Permissions::from_mode(0o755)).unwrap();
        let preseed = shared_dir.join("preseed.json");
        write_private_file_atomic(&preseed, b"{}\n").unwrap();
        assert_eq!(
            fs::metadata(&shared_dir).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(
            fs::metadata(&preseed).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_format_unix_timestamp_utc_and_symlink_guards() {
        assert_eq!(format_unix_timestamp_utc(0), "unknown");
        assert_eq!(format_unix_timestamp_utc(1), "1970-01-01 00:00 UTC");
        // Leap day 2024-02-29 12:34 UTC -> 1709210040
        assert_eq!(
            format_unix_timestamp_utc(1_709_210_040),
            "2024-02-29 12:34 UTC"
        );
        // 2026-11-26 20:00 UTC -> 1795723200
        assert_eq!(
            format_unix_timestamp_utc(1_795_723_200),
            "2026-11-26 20:00 UTC"
        );

        let dir = env::temp_dir().join(format!("strata-core-symguard-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let sub = dir.join("base/sub");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("ok.txt"), b"ok").unwrap();
        assert!(ensure_no_symlink_components(&dir.join("base"), Path::new("sub/ok.txt")).is_ok());
        assert!(ensure_subtree_has_no_symlinks(&dir.join("base")).is_ok());
        std::os::unix::fs::symlink("/etc/passwd", sub.join("evil")).unwrap();
        assert!(ensure_no_symlink_components(&dir.join("base"), Path::new("sub/evil")).is_err());
        assert!(ensure_subtree_has_no_symlinks(&dir.join("base")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_fwupd_refresh_switch_guard_pauses_resets_and_restores() {
        let dir = env::temp_dir().join(format!("strata-core-fwupd-guard-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let log_path = dir.join("systemctl.log");
        let enabled_flag = dir.join("timer_enabled");
        fs::write(&enabled_flag, b"1").unwrap();

        let fake_systemctl = dir.join("fake-systemctl");
        let script = format!(
            "#!/bin/sh\n\
             printf '%s\\n' \"$*\" >> \"{}\"\n\
             case \"$1\" in\n\
               is-active) exit 0 ;;\n\
               show) printf 'activating\\n'; exit 0 ;;\n\
               is-failed) exit 0 ;;\n\
               is-enabled) test -f \"{}\" ;;\n\
               stop|reset-failed|start) exit 0 ;;\n\
               *) exit 0 ;;\n\
             esac\n",
            log_path.display(),
            enabled_flag.display()
        );
        fs::write(&fake_systemctl, script).unwrap();
        fs::set_permissions(&fake_systemctl, fs::Permissions::from_mode(0o755)).unwrap();

        // Non-switch actions must never invoke systemctl.
        let boot_guard = FwupdRefreshSwitchGuard::enter_for_action("boot");
        assert!(!boot_guard.restart_timer);
        drop(boot_guard);
        assert!(!log_path.exists());

        // Case 1: timer active + oneshot service activating + failed -> stop, reset, restart timer on drop
        {
            let guard = FwupdRefreshSwitchGuard::enter_with_bin(fake_systemctl.display().to_string());
            assert!(guard.restart_timer);
        }
        let log = fs::read_to_string(&log_path).unwrap();
        assert!(log.contains("stop fwupd-refresh.timer"));
        assert!(log.contains("stop fwupd-refresh.service"));
        assert!(log.contains("reset-failed fwupd-refresh.service"));
        assert!(log.contains("start fwupd-refresh.timer"));

        // Case 2: if new generation disabled fwupd, drop must NOT restart fwupd-refresh.timer
        fs::write(&log_path, b"").unwrap();
        fs::remove_file(&enabled_flag).unwrap();
        {
            let _guard = FwupdRefreshSwitchGuard::enter_with_bin(fake_systemctl.display().to_string());
        }
        let log2 = fs::read_to_string(&log_path).unwrap();
        assert!(log2.contains("stop fwupd-refresh.timer"));
        assert!(!log2.contains("start fwupd-refresh.timer"));

        let _ = fs::remove_dir_all(&dir);
    }
}
