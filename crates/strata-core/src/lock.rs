//! Advisory `flock` Concurrency Locks, SHA-256 CAS Hashing, Atomic I/O,
//! and Privilege Escalation Helpers (shared by `strata-core`, `strata-priv-helper`, `strata-desktop`).

use std::env;
use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const LOCK_EX: i32 = 2;
const LOCK_NB: i32 = 4;
const LOCK_UN: i32 = 8;
const W_OK: i32 = 2;
const O_NOFOLLOW: i32 = 0x20000;

extern "C" {
    fn flock(fd: i32, operation: i32) -> i32;
    fn geteuid() -> u32;
    fn getuid() -> u32;
    fn access(pathname: *const std::os::raw::c_char, mode: i32) -> i32;
}

pub fn is_root() -> bool {
    unsafe { geteuid() == 0 }
}

pub fn is_permission_denied(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::PermissionDenied || err.raw_os_error() == Some(13)
}

pub fn is_writable_path(path: &Path) -> bool {
    if is_root() {
        return true;
    }
    match CString::new(path.as_os_str().as_bytes()) {
        Ok(c_path) => unsafe { access(c_path.as_ptr(), W_OK) == 0 },
        Err(_) => false,
    }
}

/// Pure-Rust FIPS 180-4 SHA-256 hex digest for compare-and-swap manifest writes.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(((data.len() + 9 + 63) / 64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }

    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{:08x}", word));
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
    let Some(sudo_bin) = find_in_path("/run/wrappers/bin/sudo").or_else(|| find_in_path("sudo")) else {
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
    let uid = unsafe { getuid() };
    env::temp_dir().join(format!("strata-user-{}.lock", uid))
}

pub struct FileLock {
    _file: File,
    fallback: bool,
}

impl Drop for FileLock {
    fn drop(&mut self) {
        unsafe {
            flock(self._file.as_raw_fd(), LOCK_UN);
        }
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
            .custom_flags(O_NOFOLLOW)
            .open(path)
            .map_err(|e| format!("failed to open lock file {}: {}", path.display(), e))?;
        let flags = if non_blocking { LOCK_EX | LOCK_NB } else { LOCK_EX };
        let rc = unsafe { flock(file.as_raw_fd(), flags) };
        if rc != 0 {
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
                .custom_flags(O_NOFOLLOW)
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
                return Err(format!("failed to open lock file {}: {}", path.display(), e));
            }
        };

        let flags = if non_blocking { LOCK_EX | LOCK_NB } else { LOCK_EX };
        let rc = unsafe { flock(file.as_raw_fd(), flags) };
        if rc != 0 {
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
                format!("refusing to write private file through symlink {}", path.display()),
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

    let write_res = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .and_then(|mut f| {
            f.write_all(content)?;
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
            f.sync_all()
        });
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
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

pub fn backup_flake_lock_direct(flake_dir: &Path, keep: usize) -> Result<(), String> {
    let lock_path = flake_dir.join("flake.lock");
    if lock_path.exists() {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let bak_path = flake_dir.join(format!("flake.lock.bak-{}", ts));
        let bak_is_symlink = fs::symlink_metadata(&bak_path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        if bak_is_symlink {
            return Err(format!(
                "refusing to overwrite symlinked flake.lock backup {}",
                bak_path.display()
            ));
        }
        fs::copy(&lock_path, &bak_path).map_err(|e| {
            format!(
                "failed to back up {} to {}: {}",
                lock_path.display(),
                bak_path.display(),
                e
            )
        })?;
        prune_lock_backups(flake_dir, keep);
    }
    Ok(())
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
            let entry = entry.map_err(|e| {
                format!("failed to read entry in '{}': {}", root.display(), e)
            })?;
            ensure_subtree_has_no_symlinks(&entry.path())?;
        }
    }
    Ok(())
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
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

#[cfg(test)]
mod tests {
    use super::*;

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
            assert!(FileLock::acquire_strict(&p, true).is_err(), "second non-blocking lock must fail");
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

        assert_eq!(fs::metadata(&secrets).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o600);

        let link = secrets.join("link.passwd");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(write_secret_file_direct(&link, b"$y$j9T$salt$hash2\n").is_err());

        // write_private_file_atomic preserves existing parent dir permissions (e.g. 0755)
        let shared_dir = dir.join("shared");
        fs::create_dir_all(&shared_dir).unwrap();
        fs::set_permissions(&shared_dir, fs::Permissions::from_mode(0o755)).unwrap();
        let preseed = shared_dir.join("preseed.json");
        write_private_file_atomic(&preseed, b"{}\n").unwrap();
        assert_eq!(fs::metadata(&shared_dir).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(fs::metadata(&preseed).unwrap().permissions().mode() & 0o777, 0o600);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_format_unix_timestamp_utc_and_symlink_guards() {
        assert_eq!(format_unix_timestamp_utc(0), "unknown");
        assert_eq!(format_unix_timestamp_utc(1), "1970-01-01 00:00 UTC");
        // Leap day 2024-02-29 12:34 UTC -> 1709210040
        assert_eq!(format_unix_timestamp_utc(1_709_210_040), "2024-02-29 12:34 UTC");
        // 2026-11-26 20:00 UTC -> 1795723200
        assert_eq!(format_unix_timestamp_utc(1_795_723_200), "2026-11-26 20:00 UTC");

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
}
