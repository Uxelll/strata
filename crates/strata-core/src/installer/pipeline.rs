//! Fast Flake Staging, Disko Execution, Zram/Disk-Scratch Orchestration, Password Hashing,
//! Buffered Progress Streaming, Target Repair & Stage Timing Instrumentation.

use crate::config::AppConfig;
use crate::hardware::{
    compute_nix_resource_profile, detect_cpu_count, read_memory_telemetry, NixResourceProfile,
};
use crate::installer::disks::{
    capture_disk_identity, is_live_or_backing_disk, is_whole_disk_path, is_whole_disk_target,
    verify_unchanged_disk, DiskIdentity,
};
use crate::json::JsonValue;
use crate::lock::{is_root, write_secret_file_direct, O_NOFOLLOW_FLAG};
use crate::schema::{normalize_to_v2, validate_manifest, validate_preseed};
use crate::ProgressEvent;
use std::collections::VecDeque;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, Write};
use std::os::unix::fs::{chown, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const INSTALL_LOG_PATH: &str = "/tmp/strata-install.log";
pub const LITE_MIN_LIVE_STORE_BYTES: u64 = 1024 * 1024 * 1024;

pub fn install_media_is_network_text(raw: &str) -> bool {
    raw.trim() == "network"
}

pub fn is_network_install_media(mounts_content: &str) -> bool {
    if let Ok(v) = env::var("STRATA_INSTALL_MEDIA") {
        return install_media_is_network_text(&v);
    }
    match fs::read_to_string("/etc/strata/install-media") {
        Ok(raw) => install_media_is_network_text(&raw),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            crate::hardware::is_live_cd_mounts(mounts_content)
        }
        Err(_) => false,
    }
}

fn live_store_available_bytes() -> Result<u64, String> {
    let st = rustix::fs::statvfs("/nix/store")
        .map_err(|e| format!("failed to inspect available /nix/store capacity: {}", e))?;
    let block = if st.f_frsize > 0 { st.f_frsize } else { st.f_bsize };
    Ok(st.f_bavail.saturating_mul(block))
}

pub fn ensure_live_store_capacity(available: u64, required: u64) -> Result<u64, String> {
    if available < required {
        return Err(format!(
            "Insufficient live-store capacity for the lightweight installer: {} MiB available, {} MiB required. Disk unchanged. Use the seeded installer image or add live storage.",
            available / (1024 * 1024),
            required / (1024 * 1024)
        ));
    }
    Ok(available)
}

struct LuksKeyGuard {
    path: PathBuf,
    file: File,
    len: usize,
}

impl LuksKeyGuard {
    fn stage(path: PathBuf, key: &[u8]) -> std::io::Result<Self> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        let mut guard = Self {
            path,
            file,
            len: key.len(),
        };
        guard.file.write_all(key)?;
        guard
            .file
            .set_permissions(fs::Permissions::from_mode(0o600))?;
        guard.file.sync_all()?;
        Ok(guard)
    }
}

impl Drop for LuksKeyGuard {
    fn drop(&mut self) {
        use std::os::unix::fs::MetadataExt;
        if self.file.rewind().is_ok() {
            let _ = self.file.write_all(&vec![0u8; self.len.max(64)]);
            let _ = self.file.sync_all();
        }
        if let (Ok(file), Ok(entry)) = (self.file.metadata(), fs::symlink_metadata(&self.path)) {
            if (file.dev(), file.ino()) == (entry.dev(), entry.ino()) {
                let _ = fs::remove_file(&self.path);
            }
        }
    }
}

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn create(path: PathBuf) -> std::io::Result<Self> {
        fs::create_dir(&path)?;
        Ok(Self { path })
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageTiming {
    pub stage: String,
    pub elapsed_ms: u64,
}

pub fn format_stage_timings(timings: &[StageTiming]) -> String {
    timings
        .iter()
        .map(|t| {
            let secs = (t.elapsed_ms as f64) / 1000.0;
            format!("{} {:.1}s", t.stage, secs)
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn hash_password(plaintext: &str) -> Result<String, String> {
    if plaintext.is_empty() {
        return Err("password must not be empty".to_string());
    }

    let mut candidates = Vec::new();
    if let Some(baked) = option_env!("STRATA_MKPASSWD_BIN") {
        if !baked.is_empty() {
            candidates.push(baked.to_string());
        }
    }
    candidates.push("mkpasswd".to_string());

    for bin in candidates {
        if let Ok(mut child) = Command::new(&bin)
            .args(["-m", "yescrypt", "-s"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut sin) = child.stdin.take() {
                let _ = sin.write_all(format!("{}\n", plaintext).as_bytes());
                let _ = sin.flush();
                drop(sin);
            }
            if let Ok(out) = child.wait_with_output() {
                if out.status.success() {
                    let h = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if h.starts_with("$y$") || h.starts_with('$') {
                        return Ok(h);
                    }
                }
            }
        }
    }

    if let Ok(mut child) = Command::new("openssl")
        .args(["passwd", "-6", "-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut sin) = child.stdin.take() {
            let _ = sin.write_all(format!("{}\n", plaintext).as_bytes());
            let _ = sin.flush();
            drop(sin);
        }
        if let Ok(out) = child.wait_with_output() {
            if out.status.success() {
                let h = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if h.starts_with("$6$") {
                    return Ok(h);
                }
            }
        }
    }

    Err("neither `mkpasswd` (yescrypt) nor `openssl passwd` is available to hash the password; refusing to create a weak or unauthenticated credential".to_string())
}

pub fn generate_machine_id() -> String {
    if let Ok(uuid) = fs::read_to_string("/proc/sys/kernel/random/uuid") {
        let hex: String = uuid
            .trim()
            .chars()
            .filter(|c| c.is_ascii_hexdigit())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        if hex.len() == 32 {
            return hex;
        }
    }
    if let Ok(mut f) = File::open("/dev/urandom") {
        let mut buf = [0u8; 16];
        if f.read_exact(&mut buf).is_ok() {
            let mut out = String::with_capacity(32);
            for b in &buf {
                out.push_str(&format!("{:02x}", b));
            }
            return out;
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    format!("{:032x}", nanos)
}

pub fn is_valid_machine_id_content(s: &str) -> bool {
    let trimmed = s.trim();
    trimmed.len() == 32 && trimmed.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn ensure_target_machine_id(target_root: &Path) -> Result<String, String> {
    let persist_etc = target_root.join("persist/etc");
    let root_etc = target_root.join("etc");
    fs::create_dir_all(&persist_etc)
        .map_err(|e| format!("failed to create {}: {}", persist_etc.display(), e))?;
    fs::create_dir_all(&root_etc)
        .map_err(|e| format!("failed to create {}: {}", root_etc.display(), e))?;

    let persist_mid_path = persist_etc.join("machine-id");
    let root_mid_path = root_etc.join("machine-id");

    let existing_persist = fs::read_to_string(&persist_mid_path).unwrap_or_default();
    let existing_root = fs::read_to_string(&root_mid_path).unwrap_or_default();

    let machine_id = if is_valid_machine_id_content(&existing_persist) {
        existing_persist.trim().to_ascii_lowercase()
    } else if is_valid_machine_id_content(&existing_root) {
        existing_root.trim().to_ascii_lowercase()
    } else {
        generate_machine_id()
    };

    let content = format!("{}\n", machine_id);
    fs::write(&persist_mid_path, &content)
        .map_err(|e| format!("failed to write {}: {}", persist_mid_path.display(), e))?;
    let _ = fs::set_permissions(&persist_mid_path, fs::Permissions::from_mode(0o444));

    fs::write(&root_mid_path, &content)
        .map_err(|e| format!("failed to write {}: {}", root_mid_path.display(), e))?;
    let _ = fs::set_permissions(&root_mid_path, fs::Permissions::from_mode(0o444));

    if is_root() {
        let _ = chown(&persist_mid_path, Some(0), Some(0));
        let _ = chown(&root_mid_path, Some(0), Some(0));
    }

    Ok(machine_id)
}

fn should_skip_flake_entry(name: &str) -> bool {
    name == ".git"
        || name == "target"
        || name == ".direnv"
        || name == "result"
        || name.starts_with("result-")
}

const MAX_FLAKE_COPY_DEPTH: usize = 32;

fn copy_flake_tree_recursive(
    src_root_canon: &Path,
    src_dir: &Path,
    dst_dir: &Path,
    running_as_root: bool,
    depth: usize,
    active_dirs: &mut Vec<PathBuf>,
) -> Result<(), String> {
    if depth > MAX_FLAKE_COPY_DEPTH {
        return Err(format!(
            "refusing flake directory nesting deeper than {} levels at '{}'",
            MAX_FLAKE_COPY_DEPTH,
            src_dir.display()
        ));
    }
    let dir_canon = fs::canonicalize(src_dir)
        .map_err(|e| format!("failed to canonicalize {}: {}", src_dir.display(), e))?;
    if active_dirs.iter().any(|d| d == &dir_canon) {
        return Err(format!(
            "refusing recursive directory symlink cycle at '{}'",
            src_dir.display()
        ));
    }
    active_dirs.push(dir_canon);

    let res = (|| -> Result<(), String> {
        fs::create_dir_all(dst_dir)
            .map_err(|e| format!("failed to create {}: {}", dst_dir.display(), e))?;
        let _ = fs::set_permissions(dst_dir, fs::Permissions::from_mode(0o755));
        if running_as_root {
            let _ = chown(dst_dir, Some(0), Some(0));
        }

        let entries = fs::read_dir(src_dir)
            .map_err(|e| format!("failed to list {}: {}", src_dir.display(), e))?;

        for entry in entries {
            let entry = entry
                .map_err(|e| format!("directory entry error in {}: {}", src_dir.display(), e))?;
            let fname = entry.file_name();
            let fname_str = fname.to_string_lossy();
            if should_skip_flake_entry(&fname_str) {
                continue;
            }
            let src_path = entry.path();
            let dst_path = dst_dir.join(&fname);
            let meta = fs::symlink_metadata(&src_path)
                .map_err(|e| format!("failed to stat {}: {}", src_path.display(), e))?;

            if meta.file_type().is_symlink() {
                let resolved = fs::canonicalize(&src_path).map_err(|e| {
                    format!(
                        "refusing broken symlink '{}' while staging flake: {}",
                        src_path.display(),
                        e
                    )
                })?;
                if !resolved.starts_with(src_root_canon) {
                    return Err(format!(
                        "refusing symlink escape '{}' -> '{}' outside flake root",
                        src_path.display(),
                        resolved.display()
                    ));
                }
                if resolved.is_dir() {
                    copy_flake_tree_recursive(
                        src_root_canon,
                        &resolved,
                        &dst_path,
                        running_as_root,
                        depth + 1,
                        active_dirs,
                    )?;
                } else {
                    fs::copy(&resolved, &dst_path).map_err(|e| {
                        format!(
                            "failed to copy resolved file {} -> {}: {}",
                            resolved.display(),
                            dst_path.display(),
                            e
                        )
                    })?;
                    let mode = if fs::metadata(&resolved)
                        .map(|m| (m.permissions().mode() & 0o111) != 0)
                        .unwrap_or(false)
                    {
                        0o755
                    } else {
                        0o644
                    };
                    let _ = fs::set_permissions(&dst_path, fs::Permissions::from_mode(mode));
                    if running_as_root {
                        let _ = chown(&dst_path, Some(0), Some(0));
                    }
                }
            } else if meta.file_type().is_dir() {
                copy_flake_tree_recursive(
                    src_root_canon,
                    &src_path,
                    &dst_path,
                    running_as_root,
                    depth + 1,
                    active_dirs,
                )?;
            } else if meta.file_type().is_file() {
                fs::copy(&src_path, &dst_path).map_err(|e| {
                    format!(
                        "failed to copy {} -> {}: {}",
                        src_path.display(),
                        dst_path.display(),
                        e
                    )
                })?;
                let mode = if (meta.permissions().mode() & 0o111) != 0 {
                    0o755
                } else {
                    0o644
                };
                let _ = fs::set_permissions(&dst_path, fs::Permissions::from_mode(mode));
                if running_as_root {
                    let _ = chown(&dst_path, Some(0), Some(0));
                }
            }
        }
        Ok(())
    })();

    active_dirs.pop();
    res
}

/// Pure-Rust single-pass flake staging: skips `.git`/`target`/build symlinks upfront, enforces
/// writable `0644`/`0755` permissions and root ownership inline, and writes `manifest.json`
/// without spawning `cp`, `chmod`, `chown`, or `rm` subprocesses.
pub fn stage_clean_flake_copy(
    src_flake: &Path,
    dst_dir: &Path,
    manifest_doc: &JsonValue,
) -> Result<(), String> {
    if !src_flake.join("flake.nix").exists() {
        return Err(format!(
            "source directory '{}' does not contain a StrataOS flake.nix",
            src_flake.display()
        ));
    }
    let src_canon = fs::canonicalize(src_flake)
        .map_err(|e| format!("failed to canonicalize {}: {}", src_flake.display(), e))?;
    let running_as_root = is_root();
    let mut active_dirs = Vec::new();
    copy_flake_tree_recursive(
        &src_canon,
        &src_canon,
        dst_dir,
        running_as_root,
        0,
        &mut active_dirs,
    )?;

    let mf_file = dst_dir.join("manifest.json");
    fs::write(&mf_file, format!("{}\n", manifest_doc.to_string_pretty()))
        .map_err(|e| format!("failed to write {}: {}", mf_file.display(), e))?;
    let _ = fs::set_permissions(&mf_file, fs::Permissions::from_mode(0o644));
    if running_as_root {
        let _ = chown(&mf_file, Some(0), Some(0));
    }
    Ok(())
}

pub fn sanitize_manifest_for_target(preseed_or_v2: &JsonValue) -> JsonValue {
    let mut clean = normalize_to_v2(preseed_or_v2);
    clean.remove("password");
    clean.remove("passwordHash");
    clean.remove("luksPassword");
    clean.remove("confirmDisk");
    clean.remove("diskIdentity");
    if let Some(storage) = clean.get_mut("storage") {
        storage.remove("luksKeyFile");
    }
    clean.remove("luksKeyFile");
    clean
}

fn resolve_password_hash(raw_doc: &JsonValue) -> Result<String, String> {
    if let Some(h) = raw_doc.get("passwordHash").and_then(|v| v.as_str()) {
        let trimmed = h.trim();
        if !trimmed.is_empty() && trimmed != "!" {
            return Ok(trimmed.to_string());
        }
    }
    if let Some(pw) = raw_doc.get("password").and_then(|v| v.as_str()) {
        if !pw.is_empty() {
            return hash_password(pw);
        }
    }
    Ok("!".to_string())
}

struct BufferedInstallLogger {
    writer: Option<BufWriter<File>>,
}

impl BufferedInstallLogger {
    fn open() -> Self {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o640)
            .custom_flags(O_NOFOLLOW_FLAG)
            .open(INSTALL_LOG_PATH)
            .ok();
        Self {
            writer: file.map(BufWriter::new),
        }
    }

    fn write_line(&mut self, line: &str) {
        if let Some(w) = self.writer.as_mut() {
            let _ = writeln!(w, "{}", line);
        }
    }

    fn flush(&mut self) {
        if let Some(w) = self.writer.as_mut() {
            let _ = w.flush();
        }
    }
}

fn append_install_log(line: &str) {
    let mut logger = BufferedInstallLogger::open();
    logger.write_line(line);
    logger.flush();
}

fn parse_install_milestone(
    trimmed: &str,
    copied_count: &mut usize,
    built_count: &mut usize,
    stage_floor_pct: &mut usize,
    base_pct: usize,
    max_pct: usize,
    elapsed_secs: u64,
) -> Option<String> {
    let span = max_pct.saturating_sub(base_pct);
    let bump = |floor: &mut usize, frac_num: usize, frac_den: usize| {
        let target = base_pct + (span * frac_num) / frac_den;
        if target > *floor {
            *floor = target.min(max_pct);
        }
    };

    if let Some(rest) = trimmed.strip_prefix("copying path '") {
        *copied_count += 1;
        let pkg = rest
            .split('\'')
            .next()
            .and_then(|s| s.rsplit('/').next())
            .unwrap_or("store path");
        bump(stage_floor_pct, 1, 10);
        Some(format!("Copying {} ({} paths copied)", pkg, *copied_count))
    } else if let Some(rest) = trimmed.strip_prefix("building '") {
        *built_count += 1;
        let drv = rest
            .split('\'')
            .next()
            .and_then(|s| s.rsplit('/').next())
            .unwrap_or("derivation");
        bump(stage_floor_pct, 5, 10);
        Some(format!("Building {} ({} built)", drv, *built_count))
    } else if trimmed.starts_with("downloading '") || trimmed.starts_with("fetching ") {
        bump(stage_floor_pct, 1, 10);
        Some(format!(
            "Fetching binary substitutes ({}s elapsed)",
            elapsed_secs
        ))
    } else if trimmed.starts_with("building the flake") || trimmed.starts_with("evaluating ") {
        Some(format!(
            "Evaluating StrataOS flake configuration ({}s elapsed)",
            elapsed_secs
        ))
    } else if trimmed.contains("Created EFI boot entry") {
        bump(stage_floor_pct, 95, 100);
        Some(format!("EFI bootloader registered: {}", trimmed))
    } else if trimmed.contains("installing the boot loader")
        || trimmed.contains("systemd-boot")
        || trimmed.contains("updating systemd-boot")
        || trimmed.contains("Copied \"/nix/store/")
    {
        bump(stage_floor_pct, 88, 100);
        Some("Installing systemd-boot EFI bootloader entries".to_string())
    } else if trimmed.contains("installation finished!") {
        bump(stage_floor_pct, 99, 100);
        Some("nixos-install completed successfully; finalizing target...".to_string())
    } else if trimmed.contains("setting up /etc") {
        bump(stage_floor_pct, 82, 100);
        Some("Activating stateless /etc & /persist layout".to_string())
    } else if trimmed.contains("Formatting")
        || trimmed.contains("mkfs.")
        || trimmed.contains("btrfs")
    {
        bump(stage_floor_pct, 4, 10);
        Some("Formatting GPT partitions & Btrfs subvolumes".to_string())
    } else {
        None
    }
}

fn run_logged_command_with_progress(
    cmd: &mut Command,
    phase_label: &str,
    base_pct: usize,
    max_pct: usize,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<(), (i32, Vec<String>)> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut logger = BufferedInstallLogger::open();
    let mut child = cmd.spawn().map_err(|e| {
        let msg = format!("failed to spawn {}: {}", phase_label, e);
        logger.write_line(&msg);
        logger.flush();
        (1, vec![msg])
    })?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = std::sync::mpsc::channel::<String>();

    if let Some(out) = stdout {
        let tx_out = tx.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(out);
            for l in reader.lines().map_while(Result::ok) {
                if tx_out.send(l).is_err() {
                    break;
                }
            }
        });
    }
    if let Some(err) = stderr {
        let tx_err = tx.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(err);
            for l in reader.lines().map_while(Result::ok) {
                if tx_err.send(l).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);

    let mut first_err: Vec<String> = Vec::new();
    let mut saw_err = false;
    let mut recent_lines: VecDeque<String> = VecDeque::with_capacity(64);
    let mut line_count: usize = 0;
    let mut copied_count: usize = 0;
    let mut built_count: usize = 0;
    let mut stage_floor_pct: usize = base_pct;
    let mut last_detail = format!("Running {}...", phase_label);
    let start = Instant::now();
    let mut last_emit = Instant::now();
    let mut exit_status: Option<std::process::ExitStatus> = None;
    let mut exited_at: Option<Instant> = None;
    const PROGRESS_THROTTLE: Duration = Duration::from_millis(50);

    let handle_line = |raw_line: String,
                       logger: &mut BufferedInstallLogger,
                       first_err: &mut Vec<String>,
                       saw_err: &mut bool,
                       recent_lines: &mut VecDeque<String>,
                       line_count: &mut usize,
                       copied_count: &mut usize,
                       built_count: &mut usize,
                       stage_floor_pct: &mut usize,
                       last_detail: &mut String,
                       last_emit: &mut Instant,
                       emit: &mut dyn FnMut(ProgressEvent)| {
        let line = crate::nix_log::strip_ansi(&raw_line);
        *line_count += 1;
        logger.write_line(&line);
        if !*saw_err {
            let lower = line.to_ascii_lowercase();
            if lower.contains("error:") || lower.contains("failed") || lower.contains("cannot build")
            {
                *saw_err = true;
            }
        }
        if *saw_err && first_err.len() < 20 {
            first_err.push(line.clone());
        }
        if recent_lines.len() >= 60 {
            recent_lines.pop_front();
        }
        recent_lines.push_back(line.clone());

        let trimmed = line.trim();
        let elapsed_secs = start.elapsed().as_secs();
        let milestone = parse_install_milestone(
            trimmed,
            copied_count,
            built_count,
            stage_floor_pct,
            base_pct,
            max_pct,
            elapsed_secs,
        );
        let is_milestone = milestone.is_some();
        if is_milestone {
            logger.flush();
        } else if last_emit.elapsed() < PROGRESS_THROTTLE {
            return;
        }

        let span = max_pct.saturating_sub(base_pct);
        // Smooth asymptotic curve based on copied/built/lines, anchored by real milestones.
        let activity = (*copied_count * 2) + (*built_count * 8) + (*line_count / 4);
        let curve_pct =
            base_pct + ((activity * span) / (activity + 350).max(1)).min(span.saturating_sub(1));
        let pct = curve_pct.max(*stage_floor_pct).min(max_pct);

        let detail = milestone.unwrap_or_else(|| {
            if *copied_count > 0 || *built_count > 0 {
                format!(
                    "{} copied · {} built · {}s elapsed",
                    *copied_count, *built_count, elapsed_secs
                )
            } else {
                format!("{} log lines · {}s elapsed", *line_count, elapsed_secs)
            }
        });
        *last_detail = detail.clone();
        *last_emit = Instant::now();
        emit(ProgressEvent {
            percent: pct,
            phase: phase_label.to_string(),
            detail,
            log_line: Some(line),
        });
    };

    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                handle_line(
                    line,
                    &mut logger,
                    &mut first_err,
                    &mut saw_err,
                    &mut recent_lines,
                    &mut line_count,
                    &mut copied_count,
                    &mut built_count,
                    &mut stage_floor_pct,
                    &mut last_detail,
                    &mut last_emit,
                    on_progress,
                );
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if exit_status.is_none() {
                    if let Ok(Some(st)) = child.try_wait() {
                        exit_status = Some(st);
                        exited_at = Some(Instant::now());
                    }
                }
                if let Some(ex_at) = exited_at {
                    // Drain any remaining buffered lines for up to 500ms after child exits,
                    // then break even if a background grandchild inherited stdout/stderr FDs.
                    if ex_at.elapsed() >= Duration::from_millis(500) {
                        while let Ok(line) = rx.try_recv() {
                            handle_line(
                                line,
                                &mut logger,
                                &mut first_err,
                                &mut saw_err,
                                &mut recent_lines,
                                &mut line_count,
                                &mut copied_count,
                                &mut built_count,
                                &mut stage_floor_pct,
                                &mut last_detail,
                                &mut last_emit,
                                on_progress,
                            );
                        }
                        break;
                    }
                } else if last_emit.elapsed() >= Duration::from_secs(2) {
                    let span = max_pct.saturating_sub(base_pct);
                    let activity = (copied_count * 2) + (built_count * 8) + (line_count / 4);
                    let curve_pct = base_pct
                        + ((activity * span) / (activity + 350).max(1)).min(span.saturating_sub(1));
                    let pct = curve_pct.max(stage_floor_pct).min(max_pct);
                    last_emit = Instant::now();
                    on_progress(ProgressEvent {
                        percent: pct,
                        phase: phase_label.to_string(),
                        detail: format!("{} ({}s elapsed)", last_detail, start.elapsed().as_secs()),
                        log_line: None,
                    });
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let status = match exit_status {
        Some(st) => st,
        None => child.wait().map_err(|e| {
            let msg = format!("failed waiting for {}: {}", phase_label, e);
            logger.write_line(&msg);
            logger.flush();
            (1, recent_lines.iter().cloned().collect::<Vec<_>>())
        })?,
    };
    logger.flush();

    if status.success() {
        on_progress(ProgressEvent {
            percent: max_pct,
            phase: phase_label.to_string(),
            detail: format!("Completed in {:.1}s", start.elapsed().as_secs_f64()),
            log_line: None,
        });
        Ok(())
    } else {
        let mut combined = first_err;
        for line in recent_lines {
            if !combined.iter().any(|existing| existing == &line) {
                combined.push(line);
            }
        }
        Err((status.code().unwrap_or(1), combined))
    }
}

/// Runs a command that prints a result path on stdout while streaming stderr progress lines live.
fn run_capture_stdout_streaming_stderr(
    cmd: &mut Command,
    phase_label: &str,
    base_pct: usize,
    max_pct: usize,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, (i32, Vec<String>)> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut logger = BufferedInstallLogger::open();
    let mut child = cmd.spawn().map_err(|e| {
        let msg = format!("failed to spawn {}: {}", phase_label, e);
        logger.write_line(&msg);
        logger.flush();
        (1, vec![msg])
    })?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = std::sync::mpsc::channel::<(bool, String)>();

    if let Some(out) = stdout {
        let tx_out = tx.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                if tx_out.send((true, l)).is_err() {
                    break;
                }
            }
        });
    }
    if let Some(err) = stderr {
        let tx_err = tx.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(err).lines().map_while(Result::ok) {
                if tx_err.send((false, l)).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);

    let mut stdout_lines: Vec<String> = Vec::new();
    let mut first_err: Vec<String> = Vec::new();
    let mut saw_err = false;
    let mut recent_err: VecDeque<String> = VecDeque::with_capacity(64);
    let mut line_count: usize = 0;
    let start = Instant::now();
    let mut last_emit = Instant::now();
    let mut exit_status: Option<std::process::ExitStatus> = None;
    let mut exited_at: Option<Instant> = None;

    let mut record_err = |logger: &mut BufferedInstallLogger, line: &str| -> Option<String> {
        let parsed = crate::nix_log::parse_nix_log_line(line)?;
        let clean_line = crate::nix_log::format_nix_log_event(&parsed);
        logger.write_line(&clean_line);
        if !saw_err {
            let lower = clean_line.to_ascii_lowercase();
            if lower.contains("error:") || lower.contains("failed") || lower.contains("cannot build")
            {
                saw_err = true;
            }
        }
        if saw_err && first_err.len() < 20 {
            first_err.push(clean_line.clone());
        }
        if recent_err.len() >= 60 {
            recent_err.pop_front();
        }
        recent_err.push_back(clean_line.clone());
        Some(clean_line)
    };

    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok((is_out, line)) => {
                if is_out {
                    stdout_lines.push(line);
                } else {
                    let Some(clean_line) = record_err(&mut logger, &line) else {
                        continue;
                    };
                    line_count += 1;
                    if last_emit.elapsed() < Duration::from_millis(50) {
                        continue;
                    }
                    let span = max_pct.saturating_sub(base_pct);
                    let pct = base_pct + ((line_count * span) / (line_count + 80).max(1)).min(span);
                    let detail = if clean_line.trim().is_empty() {
                        format!(
                            "Evaluating {} ({}s elapsed)",
                            phase_label,
                            start.elapsed().as_secs()
                        )
                    } else {
                        clean_line.trim().chars().take(120).collect()
                    };
                    last_emit = Instant::now();
                    on_progress(ProgressEvent {
                        percent: pct,
                        phase: phase_label.to_string(),
                        detail,
                        log_line: Some(clean_line),
                    });
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if exit_status.is_none() {
                    if let Ok(Some(st)) = child.try_wait() {
                        exit_status = Some(st);
                        exited_at = Some(Instant::now());
                    }
                }
                if let Some(ex_at) = exited_at {
                    if ex_at.elapsed() >= Duration::from_millis(400) {
                        while let Ok((is_out, line)) = rx.try_recv() {
                            if is_out {
                                stdout_lines.push(line);
                            } else {
                                let _ = record_err(&mut logger, &line);
                            }
                        }
                        break;
                    }
                } else if last_emit.elapsed() >= Duration::from_secs(2) {
                    last_emit = Instant::now();
                    on_progress(ProgressEvent {
                        percent: base_pct,
                        phase: phase_label.to_string(),
                        detail: format!(
                            "Evaluating partition plan ({}s elapsed)...",
                            start.elapsed().as_secs()
                        ),
                        log_line: None,
                    });
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let status = match exit_status {
        Some(st) => st,
        None => child.wait().map_err(|e| {
            (
                1,
                vec![format!("failed waiting for {}: {}", phase_label, e)],
            )
        })?,
    };
    logger.flush();

    if status.success() {
        Ok(stdout_lines.join("\n").trim().to_string())
    } else {
        let mut combined = first_err;
        for line in recent_err {
            if !combined.iter().any(|existing| existing == &line) {
                combined.push(line);
            }
        }
        Err((status.code().unwrap_or(1), combined))
    }
}

/// Verifies essential post-install artifacts on the target mount root.
pub fn verify_installed_target(target_root: &Path) -> Result<Vec<String>, String> {
    let mut verified = Vec::new();
    let mut missing = Vec::new();

    let system_profile = target_root.join("nix/var/nix/profiles/system");
    if fs::symlink_metadata(&system_profile).is_ok() {
        verified.push("NixOS system profile (/nix/var/nix/profiles/system)".to_string());
    } else {
        missing.push(format!(
            "Missing NixOS system profile at {}",
            system_profile.display()
        ));
    }

    let manifest_file = target_root.join("persist/etc/nixos/manifest.json");
    if manifest_file.is_file() {
        verified.push("Declarative manifest (/persist/etc/nixos/manifest.json)".to_string());
    } else {
        missing.push(format!(
            "Missing staged manifest at {}",
            manifest_file.display()
        ));
    }

    let mid_file = target_root.join("persist/etc/machine-id");
    let mid_ok = fs::read_to_string(&mid_file)
        .map(|s| is_valid_machine_id_content(&s))
        .unwrap_or(false);
    if mid_ok {
        verified.push("Persistent machine-id (/persist/etc/machine-id)".to_string());
    } else {
        missing.push(format!(
            "Missing or invalid machine-id at {}",
            mid_file.display()
        ));
    }

    let loader_conf = target_root.join("boot/loader/loader.conf");
    let efi_dir = target_root.join("boot/EFI");
    if loader_conf.is_file() || efi_dir.is_dir() {
        verified.push("UEFI systemd-boot bootloader (/boot/loader)".to_string());
    } else {
        missing.push(format!(
            "UEFI bootloader artifacts not found under {}/boot",
            target_root.display()
        ));
    }

    if missing.is_empty() {
        Ok(verified)
    } else {
        Err(format!(
            "Post-install verification detected incomplete target state:\n• {}",
            missing.join("\n• ")
        ))
    }
}

pub fn is_transient_network_failure(recent_lines: &[String]) -> bool {
    let transient_markers = [
        "unable to download",
        "HTTP error",
        "Connection reset",
        "Connection timed out",
        "Temporary failure in name resolution",
        "SSL connect error",
        "curl error",
        "cached failure of attribute",
    ];
    let deterministic_markers = [
        "IndexError:",
        "Failed to install bootloader",
        "assertion",
        "syntax error",
        "permission denied",
        "No space left on device",
        "does not exist",
        "evaluation warning",
    ];
    let joined = recent_lines.join("\n");
    if deterministic_markers.iter().any(|m| joined.contains(m)) {
        return false;
    }
    transient_markers.iter().any(|m| joined.contains(m))
}

fn format_install_diagnosis(stage: &str, recent_lines: &[String], target_root: &Path) -> String {
    let joined = recent_lines.join("\n");
    let mut msg = format!("Installation failed during {}.\n", stage);
    if joined.contains("strata.network.dnsOverTls = 'strict' requires a DoT-capable DNS provider") {
        msg.push_str(&format!(
            "\nStrict DNS over TLS requires a compatible DNS provider.\nWhile the target is mounted, set network.dns to 'quad9', 'cloudflare', or 'mullvad' in '{}', then use 'Repair Existing Target'.",
            target_root.join("persist/etc/nixos/manifest.json").display()
        ));
    } else if joined.contains("machine-id")
        || joined.contains("IndexError: list index out of range")
    {
        msg.push_str(&format!(
            "\nCause: systemd-boot encountered an empty /etc/machine-id inside target root.\nFix: Use 'Repair Existing Target' against '{}' to regenerate machine-id and finish bootloader setup.",
            target_root.display()
        ));
    } else if joined.contains("Failed to install bootloader") || joined.contains("bootctl") {
        msg.push_str(&format!(
            "\nCause: EFI bootloader installation failed (verify UEFI boot mode and /boot mount).\nFix: Boot the live environment in UEFI mode, verify {}/boot is mounted, and use 'Repair Existing Target'.",
            target_root.display()
        ));
    } else if joined.contains("unable to download") || joined.contains("curl") {
        msg.push_str(&format!(
            "\nCause: Network download from binary cache was interrupted.\nFix: Verify network connectivity and use 'Repair Existing Target' against '{}'.",
            target_root.display()
        ));
    } else {
        msg.push_str(&format!(
            "\nFull installation log saved to {}.\nYou can resume without reformatting using 'Repair Existing Target' on '{}'.",
            INSTALL_LOG_PATH,
            target_root.display()
        ));
    }
    if !recent_lines.is_empty() {
        let start = recent_lines.len().saturating_sub(15);
        msg.push_str("\n\nLast error lines:\n");
        msg.push_str(&recent_lines[start..].join("\n"));
    }
    msg
}

pub fn stage_dry_run_install(
    _cfg: &AppConfig,
    raw_preseed: &JsonValue,
    target_root: &Path,
) -> Result<JsonValue, Vec<String>> {
    validate_preseed(raw_preseed)?;
    let clean_manifest = sanitize_manifest_for_target(raw_preseed);
    validate_manifest(&clean_manifest)?;

    let disk = clean_manifest
        .get_path(&["storage", "disk"])
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !is_whole_disk_path(disk) {
        return Err(vec![format!(
            "Target disk '{}' must be a whole-disk block device.",
            disk
        )]);
    }

    let username = clean_manifest
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("user");
    let passwd_hash = resolve_password_hash(raw_preseed).map_err(|e| vec![e])?;

    if target_root != Path::new("/mnt") {
        let staged_etc = target_root.join("persist/etc/nixos");
        let staged_secrets = target_root.join("persist/secrets");
        fs::create_dir_all(&staged_etc).map_err(|e| vec![e.to_string()])?;

        let pw_file = staged_secrets.join(format!("{}.passwd", username));
        write_secret_file_direct(&pw_file, format!("{}\n", passwd_hash).as_bytes())
            .map_err(|e| vec![e.to_string()])?;

        let mf_file = staged_etc.join("manifest.json");
        fs::write(&mf_file, format!("{}\n", clean_manifest.to_string_pretty()))
            .map_err(|e| vec![e.to_string()])?;
        let _ = fs::set_permissions(&mf_file, fs::Permissions::from_mode(0o644));

        ensure_target_machine_id(target_root).map_err(|e| vec![e])?;
    }

    Ok(clean_manifest)
}

pub fn execute_install_pipeline(
    cfg: &AppConfig,
    raw_preseed: &JsonValue,
    target_root: &Path,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    let total_start = Instant::now();
    let mut timings: Vec<StageTiming> = Vec::new();
    super::ensure_installer_runtime_env();

    if cfg.dry_run.value {
        let clean =
            stage_dry_run_install(cfg, raw_preseed, target_root).map_err(|errs| errs.join("\n"))?;
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation Complete".into(),
            detail: format!(
                "Simulated installation plan staged for {}",
                target_root.display()
            ),
            log_line: Some(clean.to_string_pretty()),
        });
        return Ok(format!(
            "[Simulation Mode] Validated installation plan and staged layout for {}",
            target_root.display()
        ));
    }

    super::require_uefi(Path::new("/sys/firmware/efi").is_dir())?;

    if target_root != Path::new("/mnt") {
        return Err(format!(
            "Live Disko installation requires target mount root '/mnt' (got '{}').",
            target_root.display()
        ));
    }

    validate_preseed(raw_preseed).map_err(|errs| errs.join("\n"))?;
    let clean_manifest = sanitize_manifest_for_target(raw_preseed);
    validate_manifest(&clean_manifest).map_err(|errs| errs.join("\n"))?;

    let disk = clean_manifest
        .get_path(&["storage", "disk"])
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if !is_whole_disk_target(&disk) {
        return Err(format!(
            "Target disk '{}' must be a whole-disk block device.",
            disk
        ));
    }
    let mounts_content = fs::read_to_string("/proc/mounts").unwrap_or_default();
    if is_live_or_backing_disk(&disk, &mounts_content) {
        return Err(format!(
            "Safety guard triggered: '{}' backs the running system or live media.",
            disk
        ));
    }

    let confirmed_identity = match raw_preseed.get("diskIdentity") {
        Some(value) => DiskIdentity::from_json(value)
            .map_err(|e| format!("Invalid disk identity in installation plan: {}", e))?,
        None => capture_disk_identity(&disk)?,
    };
    verify_unchanged_disk(&confirmed_identity, &disk, &mounts_content)?;

    let network_media = is_network_install_media(&mounts_content);
    if network_media {
        let available = live_store_available_bytes()?;
        ensure_live_store_capacity(available, LITE_MIN_LIVE_STORE_BYTES)?;
        append_install_log(&format!(
            "=== Install media: network (Lite) | live /nix/store available {} MiB ===",
            available / (1024 * 1024)
        ));
    }

    let phase1_start = Instant::now();
    on_progress(ProgressEvent {
        percent: 5,
        phase: "Phase 1/5: Preflight".into(),
        detail: "Verifying root privileges, staging clean flake & activating zram guard".into(),
        log_line: Some(":: Phase 1/5: Preflight Safety, Flake Staging & Zram Guard".into()),
    });

    if !is_root() {
        return Err(
            "System installation requires root privileges. Launch StrataOS Installer with elevated privileges (pkexec / sudo)."
                .into(),
        );
    }
    if !Path::new(&disk).exists() {
        return Err(format!("Target block device '{}' does not exist.", disk));
    }
    if !cfg.flake_dir.value.join("flake.nix").exists() {
        return Err(format!(
            "StrataOS flake.nix not found at '{}'. Configure Flake Directory first.",
            cfg.flake_dir.value.display()
        ));
    }

    let username = clean_manifest
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("user")
        .to_string();
    let passwd_hash = resolve_password_hash(raw_preseed)?;
    let ssh_keys_count = clean_manifest
        .get_path(&["security", "ssh", "authorizedKeys"])
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    if passwd_hash == "!" && ssh_keys_count == 0 {
        return Err(
            "Account lockout prevention: provide a user password or SSH authorizedKeys.".into(),
        );
    }

    let run_nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let encryption = clean_manifest
        .get_path(&["storage", "encryption"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut disko_manifest = clean_manifest.clone();
    let luks_guard = if encryption {
        let luks_pw = raw_preseed
            .get("luksPassword")
            .or_else(|| raw_preseed.get("password"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if luks_pw.is_empty() {
            return Err(
                "LUKS2 encryption is enabled, but no password or luksPassword was provided.".into(),
            );
        }
        let path = env::temp_dir().join(format!(
            "strata-luks-{}-{}.key",
            std::process::id(),
            run_nonce
        ));
        let guard = LuksKeyGuard::stage(path, luks_pw.as_bytes())
            .map_err(|e| format!("failed to stage temporary LUKS keyfile: {}", e))?;
        disko_manifest.set_path(
            &["storage", "luksKeyFile"],
            JsonValue::String(guard.path.display().to_string()),
        );
        Some(guard)
    } else {
        None
    };

    let stage_flake_guard = TempDirGuard::create(env::temp_dir().join(format!(
        "strata-install-flake-{}-{}",
        std::process::id(),
        run_nonce
    )))
    .map_err(|e| format!("failed to create flake staging directory: {e}"))?;

    // Run independent non-destructive Phase 1 preparation tasks concurrently:
    // temporary LiveCD zram activation + pure-Rust flake staging.
    let mut zram_events: Vec<ProgressEvent> = Vec::new();
    let stage_res = std::thread::scope(|s| {
        let h_stage = s.spawn(|| {
            stage_clean_flake_copy(
                &cfg.flake_dir.value,
                &stage_flake_guard.path,
                &disko_manifest,
            )
        });
        ensure_live_zram_swap(&mut |ev| zram_events.push(ev));
        h_stage
            .join()
            .unwrap_or_else(|_| Err("flake staging worker panicked".into()))
    });
    for ev in zram_events {
        on_progress(ev);
    }
    stage_res?;

    let staged_mf_raw =
        fs::read_to_string(stage_flake_guard.path.join("manifest.json")).unwrap_or_default();
    let staged_disk_ok = JsonValue::parse(&staged_mf_raw)
        .ok()
        .and_then(|d| {
            d.get_path(&["storage", "disk"])
                .and_then(|v| v.as_str())
                .map(|s| s == disk)
        })
        .unwrap_or(false);
    if !staged_disk_ok {
        return Err(format!(
            "internal safety check failed: staged manifest disk does not match '{}'",
            disk
        ));
    }

    let mem_before = read_memory_telemetry();
    let res_profile = compute_nix_resource_profile(&mem_before, detect_cpu_count());
    append_install_log(&format!(
        "=== Memory: {} | Nix profile: {} ===",
        mem_before.format_compact(),
        res_profile.summary
    ));
    let prepared = TempDirGuard::create(env::temp_dir().join(format!(
        "strata-prepared-{}-{run_nonce}",
        std::process::id()
    )))
    .map_err(|e| e.to_string())?;
    let source = prepared.path.join("flake");
    stage_clean_flake_copy(&stage_flake_guard.path, &source, &clean_manifest)?;
    let hw = Command::new("nixos-generate-config")
        .args(["--no-filesystems", "--show-hardware-config"])
        .output()
        .map_err(|e| e.to_string())?;
    if !hw.status.success() || hw.stdout.is_empty() {
        return Err("Hardware detection failed before partitioning".into());
    }
    fs::write(source.join("hardware-configuration.nix"), hw.stdout).map_err(|e| e.to_string())?;
    let prebuilt_system: Option<PathBuf> = if network_media {
        let mut preflight = Command::new("nix");
        preflight.args([
            "--extra-experimental-features",
            "nix-command flakes",
            "--log-format",
            "internal-json",
            "eval",
            "--raw",
            "--no-update-lock-file",
        ]);
        preflight.arg(format!(
            "path:{}#nixosConfigurations.strata.config.system.build.toplevel.drvPath",
            source.display()
        ));
        apply_nix_resource_args(&mut preflight, &res_profile, None);
        let drv = run_capture_stdout_streaming_stderr(
            &mut preflight,
            "Checking target configuration before partitioning",
            9,
            15,
            on_progress,
        )
        .map_err(|(_,lines)|format!("Target build failed. Disk unchanged. Check connectivity, available memory and the selected profile. Full log: {}.\n{}",INSTALL_LOG_PATH,lines.join("\n")))?;
        let drv = drv.trim();
        if !drv.starts_with("/nix/store/") || !drv.ends_with(".drv") {
            return Err(
                "Target build failed. Disk unchanged. Evaluation returned no valid derivation."
                    .into(),
            );
        }
        append_install_log(&format!(
            "=== Lite network media: evaluated target {} before partitioning ===",
            drv
        ));
        None
    } else {
        let system_link = prepared.path.join("system");
        let mut preflight = Command::new("nix");
        preflight
            .args([
                "--extra-experimental-features",
                "nix-command flakes",
                "--log-format",
                "internal-json",
                "build",
                "--no-update-lock-file",
                "--out-link",
            ])
            .arg(&system_link)
            .arg(format!(
                "path:{}#nixosConfigurations.strata.config.system.build.toplevel",
                source.display()
            ));
        apply_nix_resource_args(&mut preflight, &res_profile, None);
        run_capture_stdout_streaming_stderr(&mut preflight,"Checking target system before partitioning",9,15,on_progress)
            .map_err(|(_,lines)|format!("Target build failed. Disk unchanged. Check connectivity, available memory and the selected profile. Full log: {}.\n{}",INSTALL_LOG_PATH,lines.join("\n")))?;
        let system = fs::canonicalize(system_link)
            .map_err(|e| format!("Missing preflight system: {e}"))?;
        if !system.join("bin/switch-to-configuration").is_file() {
            return Err("Target system is incomplete. Disk unchanged.".into());
        }
        Some(system)
    };
    timings.push(StageTiming {
        stage: "Preflight".into(),
        elapsed_ms: phase1_start.elapsed().as_millis() as u64,
    });

    // Fail closed on a missing partition plan. Never retry a destructive command.
    let phase2_start = Instant::now();
    on_progress(ProgressEvent {
        percent: 15,
        phase: "Phase 2/5: Disko".into(),
        detail: format!(
            "Evaluating & running partition plan on {} (GPT + Btrfs)",
            disk
        ),
        log_line: Some(format!(
            ":: Phase 2/5: Disko partitioning on {} ({})",
            disk, res_profile.summary
        )),
    });

    let disko_attr = format!(
        "path:{}#nixosConfigurations.strata.config.system.build.diskoScript",
        stage_flake_guard.path.display()
    );
    append_install_log(&format!(
        "=== Starting Disko script build ({}) ===",
        disko_attr
    ));

    let mut build_cmd = Command::new("nix");
    build_cmd.args([
        "--extra-experimental-features",
        "nix-command flakes",
        "--log-format",
        "internal-json",
        "build",
        "--no-link",
        "--print-out-paths",
    ]);
    apply_nix_resource_args(&mut build_cmd, &res_profile, None);
    build_cmd.arg(&disko_attr);

    let script = run_capture_stdout_streaming_stderr(
        &mut build_cmd,
        "Preparing partition plan",
        16,
        24,
        on_progress,
    )
    .map_err(|(_, lines)| format_install_diagnosis("Disko build", &lines, target_root))?;
    let script = Path::new(script.trim());
    if !script.starts_with("/nix/store") || !script.is_file() {
        return Err("Partition plan changed. Disk unchanged.".into());
    }
    if network_media {
        let available = live_store_available_bytes()?;
        ensure_live_store_capacity(available, LITE_MIN_LIVE_STORE_BYTES)?;
    }
    let mounts = fs::read_to_string("/proc/mounts").map_err(|e| e.to_string())?;
    verify_unchanged_disk(&confirmed_identity, &disk, &mounts)?;
    run_logged_command_with_progress(
        &mut Command::new(script),
        "Phase 2/5: Disko Partitioning",
        25,
        42,
        on_progress,
    )
    .map_err(|(_, recent)| format_install_diagnosis("Disko script", &recent, target_root))?;

    // Immediately wipe and unlink the temporary LUKS2 keyfile now that Disko has finished.
    drop(luks_guard);
    timings.push(StageTiming {
        stage: "Disko".into(),
        elapsed_ms: phase2_start.elapsed().as_millis() as u64,
    });

    // Phase 3-4: Run 2 independent post-mount preparation tasks concurrently:
    // (1) write 0600 secret + machine-id, (2) copy the preflighted flake.
    let phase34_start = Instant::now();
    on_progress(ProgressEvent {
        percent: 45,
        phase: "Phase 3–4/5: Target Prep".into(),
        detail: "Writing 0600 secret, machine-id, target flake & hardware config concurrently"
            .into(),
        log_line: Some(
            ":: Phase 3–4/5: Provisioning secrets, machine-id, flake & hardware config".into(),
        ),
    });

    let secrets_dir = target_root.join("persist/secrets");
    let pw_file = secrets_dir.join(format!("{}.passwd", username));
    let target_etc = target_root.join("persist/etc/nixos");

    let (secrets_res, flake_res) = std::thread::scope(|s| {
        let h_sec = s.spawn(|| -> Result<String, String> {
            write_secret_file_direct(&pw_file, format!("{}\n", passwd_hash).as_bytes())
                .map_err(|e| format!("failed to write {}: {}", pw_file.display(), e))?;
            let _ = chown(&secrets_dir, Some(0), Some(0));
            let _ = chown(&pw_file, Some(0), Some(0));
            ensure_target_machine_id(target_root)
        });
        let h_flake = s.spawn(|| stage_clean_flake_copy(&source, &target_etc, &clean_manifest));
        let r_sec = h_sec
            .join()
            .unwrap_or_else(|_| Err("secret worker panicked".into()));
        let r_flake = h_flake
            .join()
            .unwrap_or_else(|_| Err("flake worker panicked".into()));
        (r_sec, r_flake)
    });
    let machine_id = secrets_res?;
    flake_res?;
    timings.push(StageTiming {
        stage: "Target Prep".into(),
        elapsed_ms: phase34_start.elapsed().as_millis() as u64,
    });

    // Redirect Nix build scratch & cache off RAM-backed `/mnt` tmpfs onto Btrfs `/mnt/nix`.
    let disk_build_dir = prepare_disk_backed_build_dir(target_root);

    let phase4_start = Instant::now();
    on_progress(ProgressEvent {
        percent: 58,
        phase: "Phase 4/5: Installing NixOS & Bootloader".into(),
        detail: format!(
            "Installing StrataOS packages & systemd-boot EFI entries (mid={}, {})",
            &machine_id[..8],
            res_profile.summary
        ),
        log_line: Some(format!(
            ":: Phase 4/5: Running nixos-install (mid={}, {}, build-dir={})...",
            machine_id,
            res_profile.summary,
            disk_build_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "default".into())
        )),
    });

    let mut installed = false;
    let mut last_err_lines: Vec<String> = Vec::new();
    for attempt in 1..=3 {
        let _ = ensure_target_machine_id(target_root);
        let mut cmd = Command::new("nixos-install");
        cmd.args(["--no-root-passwd", "--no-channel-copy", "--root"])
            .arg(target_root);
        if let Some(system) = &prebuilt_system {
            cmd.arg("--system").arg(system);
        } else {
            cmd.arg("--flake")
                .arg(format!("path:{}#strata", source.display()));
        }
        apply_nix_resource_args(&mut cmd, &res_profile, disk_build_dir.as_deref());
        let phase_lbl = if attempt == 1 {
            "Phase 4/5: Installing NixOS & Bootloader".to_string()
        } else {
            format!(
                "Phase 4/5: Installing NixOS & Bootloader (attempt {}/3)",
                attempt
            )
        };
        match run_logged_command_with_progress(&mut cmd, &phase_lbl, 60, 95, on_progress) {
            Ok(()) => {
                installed = true;
                break;
            }
            Err((_, recent)) => {
                last_err_lines = recent;
                if attempt < 3 && is_transient_network_failure(&last_err_lines) {
                    on_progress(ProgressEvent {
                        percent: 60,
                        phase: "Phase 4/5: Retrying Download".into(),
                        detail: format!(
                            "Transient network failure on attempt {}/3; retrying...",
                            attempt
                        ),
                        log_line: Some(format!(
                            "warning: transient network error on attempt {}; retrying",
                            attempt
                        )),
                    });
                    continue;
                }
                break;
            }
        }
    }

    if !installed {
        if let Some(ref bdir) = disk_build_dir {
            cleanup_disk_build_dir(bdir);
        }
        return Err(format_install_diagnosis(
            "nixos-install system closure & bootloader",
            &last_err_lines,
            target_root,
        ));
    }

    timings.push(StageTiming {
        stage: "nixos-install".into(),
        elapsed_ms: phase4_start.elapsed().as_millis() as u64,
    });

    // Phase 5/5: Verification, scratch cleanup & log persistence
    let phase5_start = Instant::now();
    on_progress(ProgressEvent {
        percent: 96,
        phase: "Phase 5/5: Verification & Finalization".into(),
        detail: "Verifying system profile, manifest, machine-id, and EFI bootloader...".into(),
        log_line: Some(
            ":: Phase 5/5: Verifying installed target and cleaning temporary build scratch..."
                .into(),
        ),
    });

    if let Some(ref bdir) = disk_build_dir {
        cleanup_disk_build_dir(bdir);
    }

    let verified_items = verify_installed_target(target_root)?;
    for item in &verified_items {
        append_install_log(&format!("✓ Verified: {}", item));
    }

    timings.push(StageTiming {
        stage: "Verify".into(),
        elapsed_ms: phase5_start.elapsed().as_millis() as u64,
    });

    let timing_summary = format_stage_timings(&timings);
    append_install_log(&format!(
        "=== Stage timings (total {:.1}s): {} ===",
        total_start.elapsed().as_secs_f64(),
        timing_summary
    ));

    let target_log_dir = target_root.join("persist/var/log");
    let _ = fs::create_dir_all(&target_log_dir);
    if fs::symlink_metadata(INSTALL_LOG_PATH)
        .map(|m| m.file_type().is_file())
        .unwrap_or(false)
    {
        let _ = fs::copy(INSTALL_LOG_PATH, target_log_dir.join("strata-install.log"));
    }

    on_progress(ProgressEvent {
        percent: 100,
        phase: "Installation Complete".into(),
        detail: format!(
            "Installed onto {} in {:.1}s ({})",
            disk,
            total_start.elapsed().as_secs_f64(),
            timing_summary
        ),
        log_line: Some(format!(
            "✓ StrataOS 2.0 installation verified in {:.1}s ({}).",
            total_start.elapsed().as_secs_f64(),
            timing_summary
        )),
    });

    Ok(format!(
        "StrataOS 2.0 installed onto {} (mounted at {}) in {:.1}s [{}]. Verified: {}.",
        disk,
        target_root.display(),
        total_start.elapsed().as_secs_f64(),
        timing_summary,
        verified_items.join(", ")
    ))
}

pub fn execute_repair_pipeline(
    cfg: &AppConfig,
    target_root: &Path,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    super::ensure_installer_runtime_env();

    if cfg.dry_run.value {
        return Ok(format!(
            "[Simulation Mode] Would repair machine-id and re-run nixos-install on {}",
            target_root.display()
        ));
    }
    if !target_root.is_absolute()
        || target_root
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!(
            "Repair target root '{}' must be a normalized absolute path without '..'.",
            target_root.display()
        ));
    }
    if !is_root() {
        return Err("Repair mode requires root privileges.".into());
    }
    let target_etc = target_root.join("persist/etc/nixos");
    if !target_etc.join("flake.nix").exists() {
        return Err(format!(
            "No staged StrataOS flake found at {} (cannot repair unmounted target).",
            target_etc.display()
        ));
    }

    ensure_live_zram_swap(on_progress);
    let mem = read_memory_telemetry();
    let res_profile = compute_nix_resource_profile(&mem, detect_cpu_count());
    let disk_build_dir = prepare_disk_backed_build_dir(target_root);

    let git_dir = target_etc.join(".git");
    if let Ok(meta) = fs::symlink_metadata(&git_dir) {
        if meta.file_type().is_symlink() {
            let _ = fs::remove_file(&git_dir);
        } else if meta.file_type().is_dir() {
            let _ = fs::remove_dir_all(&git_dir);
        }
    }
    let _ = Command::new("chown")
        .args(["-R", "0:0"])
        .arg(&target_etc)
        .status();

    let mid = ensure_target_machine_id(target_root)?;
    on_progress(ProgressEvent {
        percent: 25,
        phase: "Repair: Machine-ID".into(),
        detail: format!("Verified machine-id ({})", &mid[..8]),
        log_line: Some(format!(":: Verified persistent & root machine-id {}", mid)),
    });

    let flake_uri = format!("path:{}#strata", target_etc.display());
    let mut cmd = Command::new("nixos-install");
    cmd.args(["--no-root-passwd", "--no-channel-copy", "--root"])
        .arg(target_root)
        .args(["--flake", &flake_uri]);
    apply_nix_resource_args(&mut cmd, &res_profile, disk_build_dir.as_deref());
    let res =
        run_logged_command_with_progress(&mut cmd, "Repair: nixos-install", 30, 95, on_progress)
            .map_err(|(_, recent)| {
                format_install_diagnosis("repair nixos-install", &recent, target_root)
            })
            .and_then(|_| {
                let verified_items = verify_installed_target(target_root)?;
                on_progress(ProgressEvent {
                    percent: 100,
                    phase: "Repair Complete".into(),
                    detail: format!("Verified: {}", verified_items.join(", ")),
                    log_line: Some(format!(
                        "✓ StrataOS repair verified on {} ({}).",
                        target_root.display(),
                        verified_items.join(", ")
                    )),
                });
                Ok(format!(
                    "StrataOS repair and bootloader recovery verified on {} ({}).",
                    target_root.display(),
                    verified_items.join(", ")
                ))
            });
    if let Some(ref bdir) = disk_build_dir {
        cleanup_disk_build_dir(bdir);
    }
    res
}

/// Configures a temporary compressed zram swap device on LiveCDs that boot with
/// zero swap, preventing kernel OOM livelocks / hard freezes during `nixos-install`.
pub fn ensure_live_zram_swap(on_progress: &mut dyn FnMut(ProgressEvent)) {
    if !is_root() {
        return;
    }
    let mem = read_memory_telemetry();
    if mem.swap_total_mib > 0 || mem.total_mib == 0 {
        return;
    }

    let _ = Command::new("modprobe")
        .arg("zram")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let zram_idx: Option<String> = if Path::new("/sys/block/zram0/disksize").exists() {
        let cur = fs::read_to_string("/sys/block/zram0/disksize").unwrap_or_default();
        if cur.trim() == "0" {
            Some("0".to_string())
        } else {
            fs::read_to_string("/sys/class/zram-control/hot_add")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        }
    } else {
        fs::read_to_string("/sys/class/zram-control/hot_add")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    };

    let Some(idx) = zram_idx else {
        return;
    };

    let sys_dir = PathBuf::from(format!("/sys/block/zram{}", idx));
    let dev_path = format!("/dev/zram{}", idx);
    if !sys_dir.exists() || !Path::new(&dev_path).exists() {
        return;
    }

    // 50% of physical RAM, clamped between 1 GiB and 4 GiB
    let target_bytes: u64 =
        ((mem.total_mib / 2) * 1024 * 1024).clamp(1024 * 1024 * 1024, 4 * 1024 * 1024 * 1024);

    if fs::write(sys_dir.join("comp_algorithm"), b"zstd\n").is_err() {
        let _ = fs::write(sys_dir.join("comp_algorithm"), b"lz4\n");
    }
    if fs::write(sys_dir.join("disksize"), format!("{}\n", target_bytes)).is_err() {
        return;
    }

    let mk = Command::new("mkswap")
        .arg(&dev_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !mk {
        let _ = fs::write(sys_dir.join("reset"), b"1\n");
        return;
    }

    let on = Command::new("swapon")
        .args(["-p", "100", &dev_path])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if on {
        let gib = (target_bytes as f64) / (1024.0 * 1024.0 * 1024.0);
        let msg = format!(
            ":: Activated {:.1} GiB temporary zram swap ({}) to prevent LiveCD OOM freezes",
            gib, dev_path
        );
        append_install_log(&msg);
        on_progress(ProgressEvent {
            percent: 12,
            phase: "Memory Guard".into(),
            detail: format!("Enabled {:.1} GiB temporary zram swap", gib),
            log_line: Some(msg),
        });
    }
}

/// Prepares a build scratch & cache directory on the disk-backed target `/mnt/nix`
/// filesystem so Nix never writes build artifacts into StrataOS's RAM-backed `/mnt` tmpfs.
pub fn prepare_disk_backed_build_dir(target_root: &Path) -> Option<PathBuf> {
    let nix_dir = target_root.join("nix");
    if !nix_dir.exists() {
        return None;
    }
    let build_dir = nix_dir.join("var/nix/builds");
    let cache_dir = build_dir.join("cache");
    if fs::create_dir_all(&cache_dir).is_ok() {
        let _ = fs::set_permissions(&build_dir, fs::Permissions::from_mode(0o755));
        Some(build_dir)
    } else {
        None
    }
}

fn cleanup_disk_build_dir(build_dir: &Path) {
    if let Ok(entries) = fs::read_dir(build_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            let is_real_dir = fs::symlink_metadata(&p)
                .map(|m| m.file_type().is_dir())
                .unwrap_or(false);
            if is_real_dir {
                let _ = fs::remove_dir_all(&p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }
}

/// Applies RAM-safe Nix parallelism, eval/narinfo caching, network timeouts, and disk-backed scratch flags.
pub fn apply_nix_resource_args(
    cmd: &mut Command,
    profile: &NixResourceProfile,
    disk_build_dir: Option<&Path>,
) {
    cmd.args([
        "--max-jobs",
        &profile.max_jobs.to_string(),
        "--cores",
        &profile.cores.to_string(),
        "--option",
        "max-substitution-jobs",
        &profile.max_substitution_jobs.to_string(),
        "--option",
        "http-connections",
        &profile.http_connections.to_string(),
        "--option",
        "download-buffer-size",
        &profile.download_buffer_bytes.to_string(),
        "--option",
        "eval-cache",
        "true",
        "--option",
        "narinfo-cache-positive-ttl",
        "3600",
        "--option",
        "connect-timeout",
        "15",
        "--option",
        "stalled-download-timeout",
        "60",
        "--option",
        "warn-dirty",
        "false",
        "--option",
        "fallback",
        "true",
    ]);
    if let Some(bdir) = disk_build_dir {
        cmd.env("TMPDIR", bdir);
        cmd.args(["--option", "build-dir", &bdir.display().to_string()]);
        // Preserve host Nix eval/narinfo cache when available so Phase 4 reuses Phase 2 & install.sh cache;
        // only redirect XDG_CACHE_HOME to disk-backed target if no host cache exists.
        let host_cache_exists = env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .is_some_and(|p| p.join("nix").is_dir());
        if !host_cache_exists {
            let cache_dir = bdir.join("cache");
            cmd.env("XDG_CACHE_HOME", &cache_dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn installer_guards_only_clean_owned_staging_resources() {
        let dir = env::temp_dir().join(format!("strata-guards-{}", std::process::id()));
        let owner = TempDirGuard::create(dir.clone()).unwrap();
        let path = dir.join("key");
        fs::write(&path, b"other").unwrap();
        assert!(TempDirGuard::create(dir.clone()).is_err());
        assert!(LuksKeyGuard::stage(path.clone(), b"test").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"other");
        fs::remove_file(&path).unwrap();
        let key = LuksKeyGuard::stage(path.clone(), b"test").unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(fs::read(&path).unwrap(), b"test");
        let moved = dir.join("moved");
        fs::rename(&path, &moved).unwrap();
        fs::write(&path, b"replacement").unwrap();
        drop(key);
        assert_eq!(fs::read(&path).unwrap(), b"replacement");
        assert_eq!(fs::read(&moved).unwrap(), vec![0; 64]);
        fs::remove_file(&path).unwrap();
        drop(LuksKeyGuard::stage(path.clone(), b"retry").unwrap());
        assert!(!path.exists());
        drop(owner);
        assert!(!dir.exists());
    }

    #[test]
    fn test_install_diagnosis_distinguishes_dns_assertion_from_bootloader_failure() {
        let target = Path::new("/mnt");
        let trace = "… while evaluating definitions from '/nix/store/source/nixos/modules/system/activation/top-level.nix':";
        let lines = [
            trace.into(),
            "error: Failed assertions:".into(),
            "- strata.network.dnsOverTls = 'strict' requires a DoT-capable DNS provider (cloudflare, quad9, or mullvad), not 'system'.".into(),
        ];
        let diagnosis = format_install_diagnosis("nixos-install", &lines, target);
        assert!(diagnosis.contains("set network.dns to 'quad9'"));
        assert!(diagnosis.contains("/mnt/persist/etc/nixos/manifest.json"));
        assert!(!diagnosis.contains("EFI bootloader installation failed"));

        let diagnosis = format_install_diagnosis("nixos-install", &[trace.into()], target);
        assert!(!diagnosis.contains("EFI bootloader installation failed"));

        let lines = ["Failed to install bootloader".into()];
        let diagnosis = format_install_diagnosis("nixos-install", &lines, target);
        assert!(diagnosis.contains("EFI bootloader installation failed"));
    }

    #[test]
    fn test_parse_install_milestone_tracks_real_nixos_install_stages() {
        let mut copied = 0usize;
        let mut built = 0usize;
        let mut floor = 45usize;

        let m1 = parse_install_milestone(
            "copying path '/nix/store/abc-foo' from 'https://cache.nixos.org'...",
            &mut copied,
            &mut built,
            &mut floor,
            45,
            92,
            10,
        );
        assert!(m1.as_deref().is_some_and(|s| s.contains("Copying abc-foo")));
        assert_eq!(copied, 1);

        let m2 = parse_install_milestone(
            "building '/nix/store/abc-bar.drv'...",
            &mut copied,
            &mut built,
            &mut floor,
            45,
            92,
            25,
        );
        assert!(m2
            .as_deref()
            .is_some_and(|s| s.contains("Building abc-bar.drv")));
        assert_eq!(built, 1);

        let m3 = parse_install_milestone(
            "setting up /etc...",
            &mut copied,
            &mut built,
            &mut floor,
            45,
            92,
            60,
        );
        assert!(m3.as_deref().is_some_and(|s| s.contains("/etc")));
        assert!(floor >= 80);

        let m4 = parse_install_milestone(
            "Created EFI boot entry \"fallback linux boot manager\"",
            &mut copied,
            &mut built,
            &mut floor,
            45,
            92,
            80,
        );
        assert!(m4.as_deref().is_some_and(|s| s.contains("EFI")));
        assert!(floor >= 88);

        let m5 = parse_install_milestone(
            "installation finished!",
            &mut copied,
            &mut built,
            &mut floor,
            45,
            92,
            90,
        );
        assert!(m5.as_deref().is_some_and(|s| s.contains("completed")));
        assert!(floor >= 91);
    }

    #[test]
    fn test_logged_command_exits_cleanly_even_with_leaked_child_fd() {
        // Spawn a command that prints the EFI boot entry line, leaves a background
        // grandchild holding stdout open for 8s, and exits immediately with status 0.
        let mut cmd = Command::new("sh");
        cmd.args([
            "-c",
            "echo 'Created EFI boot entry \"fallback linux boot manager\"'; (sleep 8) & exit 0",
        ]);

        let mut events = Vec::new();
        let start = Instant::now();
        let res = run_logged_command_with_progress(
            &mut cmd,
            "Phase 4/5: NixOS Install",
            45,
            92,
            &mut |ev| events.push(ev),
        );
        let elapsed = start.elapsed();

        assert!(res.is_ok(), "command exited 0 and must succeed: {:?}", res);
        assert!(
            elapsed < Duration::from_secs(3),
            "must NOT hang waiting on leaked grandchild stdout FD (took {:?})",
            elapsed
        );
        assert!(events.iter().any(|e| {
            e.log_line
                .as_deref()
                .is_some_and(|l| l.contains("Created EFI boot entry"))
        }));
    }

    #[test]
    fn test_capture_stdout_streaming_stderr_preserves_root_error_and_strips_ansi() {
        let mut cmd = Command::new("sh");
        cmd.args([
            "-c",
            r#"printf '@nix {"action":"msg","level":0,"msg":"\u001b[31;1merror:\u001b[0m root fetch failed: DNS timeout"}\n' >&2
i=0
while [ $i -lt 90 ]; do
  printf '@nix {"action":"msg","level":0,"msg":"\u001b[31;1merror:\u001b[0m Cannot build drv-%d.drv (1 dependency failed)"}\n' "$i" >&2
  i=$((i + 1))
done
exit 1"#,
        ]);
        let mut events = Vec::new();
        let (_, lines) =
            run_capture_stdout_streaming_stderr(&mut cmd, "Preflight", 9, 15, &mut |ev| {
                events.push(ev)
            })
            .expect_err("command must fail");
        assert!(
            lines
                .iter()
                .any(|l| l.contains("root fetch failed: DNS timeout")),
            "root error must not be evicted by 90 cascading lines: {:?}",
            lines
        );
        assert!(
            lines.iter().all(|l| !l.contains('\x1b')),
            "ANSI escape codes must be stripped from error lines"
        );
        assert!(
            events.iter().all(|e| {
                e.log_line
                    .as_deref()
                    .is_none_or(|l| !l.contains('\x1b'))
            }),
            "ANSI escape codes must be stripped from streamed progress events"
        );
    }

    #[test]
    fn test_install_media_capacity_helpers() {
        assert!(install_media_is_network_text("network\n"));
        assert!(install_media_is_network_text(" network "));
        assert!(!install_media_is_network_text("seeded\n"));
        assert_eq!(ensure_live_store_capacity(1024, 512).unwrap(), 1024);
        let err = ensure_live_store_capacity(LITE_MIN_LIVE_STORE_BYTES - 1, LITE_MIN_LIVE_STORE_BYTES)
            .unwrap_err();
        assert!(err.contains("Insufficient live-store capacity"));
        assert!(err.contains("Disk unchanged"));
    }

    #[test]
    fn test_logged_command_preserves_root_error_and_strips_ansi() {
        let mut cmd = Command::new("sh");
        cmd.args([
            "-c",
            r#"printf '\033[31;1merror:\033[0m root disk failure\n' >&2
i=0
while [ $i -lt 85 ]; do
  printf 'cascade line %d\n' "$i" >&2
  i=$((i + 1))
done
exit 1"#,
        ]);
        let mut events = Vec::new();
        let (_, lines) =
            run_logged_command_with_progress(&mut cmd, "Disko", 25, 42, &mut |ev| events.push(ev))
                .expect_err("command must fail");
        assert!(lines.iter().any(|l| l.contains("root disk failure")));
        assert!(lines.iter().all(|l| !l.contains('\x1b')));
    }
}
