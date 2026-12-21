//! Lightweight, zero-subprocess `devenv` project scanner & generator.
//!
//! Scans one level inside `~/Projects`, detects languages from standard marker
//! files, and generates minimal, human-readable `devenv.nix` + `.envrc` files
//! without overwriting existing configuration.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const ENVRC_CONTENT: &str = "eval \"$(devenv direnvrc)\"\nuse devenv\n";
const MAX_ENVRC_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DirenvState {
    #[default]
    Unavailable,
    Allowed,
    Blocked,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DevStack {
    pub rust: bool,
    pub python: bool,
    pub javascript: bool,
    pub go: bool,
    pub cpp: bool,
    pub postgres: bool,
    pub redis: bool,
}

impl DevStack {
    pub fn is_empty(&self) -> bool {
        !(self.rust
            || self.python
            || self.javascript
            || self.go
            || self.cpp
            || self.postgres
            || self.redis)
    }

    pub fn labels(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.rust {
            out.push("Rust");
        }
        if self.python {
            out.push("Python");
        }
        if self.javascript {
            out.push("JS/TS");
        }
        if self.go {
            out.push("Go");
        }
        if self.cpp {
            out.push("C/C++");
        }
        if self.postgres {
            out.push("Postgres");
        }
        if self.redis {
            out.push("Redis");
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectEntry {
    pub name: String,
    pub path: PathBuf,
    pub detected: DevStack,
    pub has_devenv: bool,
    pub has_envrc: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Setup {
    New,
    KeepEnvrc,
    Recover,
    Existing,
    Manual,
    Blocked,
}

impl ProjectEntry {
    fn setup(&self) -> Setup {
        let nix = self.path.join("devenv.nix");
        match (present(&nix), present(&self.path.join(".envrc"))) {
            (Ok(false), Ok(false)) => Setup::New,
            (Ok(false), Ok(true)) => Setup::KeepEnvrc,
            (Ok(true), Ok(true)) => Setup::Existing,
            (Ok(true), Ok(false)) => {
                if verify(&nix, &render_devenv_nix(&self.detected)).is_ok() {
                    Setup::Recover
                } else {
                    Setup::Manual
                }
            }
            _ => Setup::Blocked,
        }
    }
}

#[derive(Default)]
pub(crate) struct ProjectScan {
    pub projects: Vec<(ProjectEntry, Setup, DirenvState)>,
    pub missing: Vec<&'static str>,
}

fn find_tool(path: &std::ffi::OsStr, name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(path).find_map(|dir| {
        if !dir.is_absolute() {
            return None;
        }
        let candidate = dir.join(name);
        candidate
            .metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .then_some(candidate)
    })
}

fn find_direnv() -> Option<PathBuf> {
    find_tool(&std::env::var_os("PATH").unwrap_or_default(), "direnv")
}

fn missing_tools(path: &std::ffi::OsStr) -> Vec<&'static str> {
    ["devenv", "direnv"]
        .into_iter()
        .filter(|name| find_tool(path, name).is_none())
        .collect()
}

fn apply_env_overrides(cmd: &mut Command, env_overrides: &[(&str, &std::ffi::OsStr)]) {
    for &(key, val) in env_overrides {
        cmd.env(key, val);
    }
}

fn direnv_status_with(
    direnv: &Path,
    dir: &Path,
    env_overrides: &[(&str, &std::ffi::OsStr)],
) -> DirenvState {
    let expected = match fs::canonicalize(dir.join(".envrc")) {
        Ok(p) => p,
        Err(_) => return DirenvState::Unavailable,
    };
    let mut cmd = Command::new(direnv);
    cmd.args(["status", "--json"])
        .current_dir(dir)
        .stdin(Stdio::null());
    apply_env_overrides(&mut cmd, env_overrides);
    let Ok(out) = cmd.output() else {
        return DirenvState::Unavailable;
    };
    if !out.status.success() {
        return DirenvState::Unavailable;
    }
    let Ok(doc) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return DirenvState::Unavailable;
    };
    let Some(found) = doc.pointer("/state/foundRC") else {
        return DirenvState::Unavailable;
    };
    let Some(found_path) = found.get("path").and_then(|v| v.as_str()) else {
        return DirenvState::Unavailable;
    };
    let found_canon = fs::canonicalize(found_path).unwrap_or_else(|_| PathBuf::from(found_path));
    if found_canon != expected {
        return DirenvState::Unavailable;
    }
    match found.get("allowed").and_then(|v| v.as_i64()) {
        Some(0) => DirenvState::Allowed,
        Some(1) | Some(2) => DirenvState::Blocked,
        _ => DirenvState::Unavailable,
    }
}

fn run_direnv_cmd(
    direnv: &Path,
    subcmd: &str,
    target: &Path,
    env_overrides: &[(&str, &std::ffi::OsStr)],
) -> Result<(), String> {
    let mut cmd = Command::new(direnv);
    cmd.arg(subcmd).arg(target).stdin(Stdio::null());
    apply_env_overrides(&mut cmd, env_overrides);
    let out = cmd
        .output()
        .map_err(|e| format!("failed to run direnv {subcmd}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if stderr.is_empty() {
            Err(format!("direnv {subcmd} exited with {}", out.status))
        } else {
            Err(stderr)
        }
    }
}

pub(crate) fn scan_workspace() -> ProjectScan {
    let path_env = std::env::var_os("PATH").unwrap_or_default();
    let direnv = find_tool(&path_env, "direnv");
    let projects = default_projects_dir()
        .map(|dir| scan_projects_dir(&dir))
        .unwrap_or_default()
        .into_iter()
        .map(|project| {
            let setup = project.setup();
            let direnv_state = if project.has_envrc {
                direnv
                    .as_deref()
                    .map(|bin| direnv_status_with(bin, &project.path, &[]))
                    .unwrap_or(DirenvState::Unavailable)
            } else {
                DirenvState::Unavailable
            };
            (project, setup, direnv_state)
        })
        .collect();
    ProjectScan {
        projects,
        missing: missing_tools(&path_env),
    }
}

/// Resolves the default `~/Projects` directory for the current user.
pub fn default_projects_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(|h| PathBuf::from(h).join("Projects"))
}

/// Detects languages present in a single project directory via marker files.
pub fn detect_stack(dir: &Path) -> DevStack {
    DevStack {
        rust: dir.join("Cargo.toml").is_file(),
        python: dir.join("pyproject.toml").is_file()
            || dir.join("requirements.txt").is_file()
            || dir.join("setup.py").is_file(),
        javascript: dir.join("package.json").is_file(),
        go: dir.join("go.mod").is_file(),
        cpp: dir.join("CMakeLists.txt").is_file() || dir.join("meson.build").is_file(),
        postgres: false,
        redis: false,
    }
}

/// Scans one directory level inside `root` for non-hidden, non-symlink project folders.
pub fn scan_projects_dir(root: &Path) -> Vec<ProjectEntry> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = match entry.file_name().into_string() {
            Ok(n) if !n.starts_with('.') => n,
            _ => continue,
        };
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        let detected = detect_stack(&path);
        let has_devenv = path.join("devenv.nix").is_file();
        let has_envrc = path.join(".envrc").is_file();
        out.push(ProjectEntry {
            name,
            path,
            detected,
            has_devenv,
            has_envrc,
        });
    }
    out.sort_by_key(|a| a.name.to_ascii_lowercase());
    out
}

/// Renders a minimal, deterministic, human-readable `devenv.nix` for `stack`.
pub fn render_devenv_nix(stack: &DevStack) -> String {
    let mut lines = vec![
        "{ pkgs, ... }:".to_string(),
        "{".to_string(),
        "  packages = [ pkgs.git ];".to_string(),
    ];

    if stack.rust {
        lines.push("  languages.rust.enable = true;".to_string());
    }
    if stack.python {
        lines.push("  languages.python.enable = true;".to_string());
    }
    if stack.javascript {
        lines.push("  languages.javascript.enable = true;".to_string());
    }
    if stack.go {
        lines.push("  languages.go.enable = true;".to_string());
    }
    if stack.cpp {
        lines.push("  languages.cplusplus.enable = true;".to_string());
    }
    if stack.postgres {
        lines.push("  services.postgres.enable = true;".to_string());
    }
    if stack.redis {
        lines.push("  services.redis.enable = true;".to_string());
    }

    lines.push("}".to_string());
    lines.push(String::new());
    lines.join("\n")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectPlan {
    path: PathBuf,
    identity: (u64, u64),
    stack: DevStack,
    markers: DevStack,
    resume: bool,
    keep: bool,
}
fn present(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(true),
        Ok(_) => Err(format!("Refusing non-regular file {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}
fn create(path: &Path, content: &str) -> Result<(), String> {
    use std::io::Write;
    let mut f =
        fs::File::create_new(path).map_err(|e| format!("Cannot create {}: {e}", path.display()))?;
    f.write_all(content.as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|e| format!("Inspect incomplete {}: {e}", path.display()))
}
fn verify(path: &Path, content: &str) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let expected = content.as_bytes();
    if !present(path)? {
        return Err(format!(
            "{} differs from preview. Inspect before retrying.",
            path.display()
        ));
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(crate::lock::O_NOFOLLOW_FLAG)
        .open(path)
        .map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() != expected.len() as u64 {
        return Err(format!(
            "{} differs from preview. Inspect before retrying.",
            path.display()
        ));
    }
    let mut buf = Vec::with_capacity(expected.len() + 1);
    file.take(expected.len() as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf == expected {
        Ok(())
    } else {
        Err(format!(
            "{} differs from preview. Inspect before retrying.",
            path.display()
        ))
    }
}
fn read_bounded_regular(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    use std::os::unix::fs::OpenOptionsExt;
    if !present(path)? {
        return Err(format!("{} is missing. Rescan before continuing.", path.display()));
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(crate::lock::O_NOFOLLOW_FLAG)
        .open(path)
        .map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err(format!("Refusing non-regular file {}", path.display()));
    }
    if meta.len() > limit as u64 {
        return Err(format!(
            "{} exceeds the {} KiB preview limit. Review and allow it manually.",
            path.display(),
            limit / 1024
        ));
    }
    let mut buf = Vec::with_capacity((meta.len() as usize).min(limit) + 1);
    file.take(limit as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() > limit {
        return Err(format!(
            "{} exceeds the {} KiB preview limit. Review and allow it manually.",
            path.display(),
            limit / 1024
        ));
    }
    Ok(buf)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirenvAllowPlan {
    path: PathBuf,
    identity: (u64, u64),
    content: Vec<u8>,
}

impl DirenvAllowPlan {
    pub fn inspect(dir: &Path) -> Result<Self, String> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        let meta = fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
        if !meta.is_dir() {
            return Err("Expected a real project directory".into());
        }
        let fd = fs::OpenOptions::new()
            .read(true)
            .custom_flags(crate::lock::O_NOFOLLOW_FLAG)
            .open(dir)
            .map_err(|e| e.to_string())?;
        let fd_meta = fd.metadata().map_err(|e| e.to_string())?;
        if (fd_meta.dev(), fd_meta.ino()) != (meta.dev(), meta.ino()) || !fd_meta.is_dir() {
            return Err("Project changed. Rescan.".into());
        }
        let root = PathBuf::from(format!("/proc/self/fd/{}", fd.as_raw_fd()));
        let content = read_bounded_regular(&root.join(".envrc"), MAX_ENVRC_BYTES)?;
        Ok(Self {
            path: dir.into(),
            identity: (fd_meta.dev(), fd_meta.ino()),
            content,
        })
    }

    pub fn preview(&self) -> String {
        let body = String::from_utf8_lossy(&self.content);
        format!("{}\n\n{}", self.path.join(".envrc").display(), body.trim_end())
    }

    pub fn apply(&self, dry_run: bool) -> Result<String, String> {
        let direnv = find_direnv();
        self.apply_with_direnv(dry_run, direnv.as_deref(), &[])
    }

    fn apply_with_direnv(
        &self,
        dry_run: bool,
        direnv: Option<&Path>,
        env_overrides: &[(&str, &std::ffi::OsStr)],
    ) -> Result<String, String> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        if dry_run {
            return Ok(self.preview());
        }
        let direnv = direnv.ok_or_else(|| {
            "direnv is not installed. Enable developer tools first.".to_string()
        })?;
        let fd = fs::OpenOptions::new()
            .read(true)
            .custom_flags(crate::lock::O_NOFOLLOW_FLAG)
            .open(&self.path)
            .map_err(|e| e.to_string())?;
        let meta = fd.metadata().map_err(|e| e.to_string())?;
        if (meta.dev(), meta.ino()) != self.identity || !meta.is_dir() {
            return Err("Project changed. Rescan.".into());
        }
        let root = PathBuf::from(format!("/proc/self/fd/{}", fd.as_raw_fd()));
        let env_fd_path = root.join(".envrc");
        let current = read_bounded_regular(&env_fd_path, MAX_ENVRC_BYTES)?;
        if current != self.content {
            return Err(".envrc changed since preview. Rescan and review again.".into());
        }
        let envrc_path = self.path.join(".envrc");
        run_direnv_cmd(direnv, "allow", &envrc_path, env_overrides)?;
        let after = read_bounded_regular(&env_fd_path, MAX_ENVRC_BYTES);
        if after.as_deref() != Ok(self.content.as_slice()) {
            let _ = run_direnv_cmd(direnv, "deny", &envrc_path, env_overrides);
            return Err(".envrc changed during approval and was denied. Rescan.".into());
        }
        Ok(format!("Allowed direnv for {}.", self.path.display()))
    }
}

impl ProjectPlan {
    pub fn inspect(dir: &Path, stack: DevStack) -> Result<Self, String> {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
        if !meta.is_dir() {
            return Err("Expected a real project directory".into());
        }
        let nix = dir.join("devenv.nix");
        let resume = present(&nix)?;
        let keep = present(&dir.join(".envrc"))?;
        if resume {
            if keep {
                return Err("Project already configured".into());
            }
            verify(&nix, &render_devenv_nix(&stack))?;
        }
        Ok(Self {
            path: dir.into(),
            identity: (meta.dev(), meta.ino()),
            stack,
            markers: detect_stack(dir),
            resume,
            keep,
        })
    }
    pub fn keeps_envrc(&self) -> bool {
        self.keep
    }

    pub fn preview(&self) -> String {
        format!(
            "{} · {} devenv.nix · {}\n{}",
            self.path.display(),
            if self.resume {
                "Keep matching"
            } else {
                "Create"
            },
            if self.keep {
                "Keep .envrc".to_string()
            } else {
                format!("Create and allow .envrc:\n{}", ENVRC_CONTENT.trim_end())
            },
            render_devenv_nix(&self.stack)
        )
    }

    pub fn apply(&self, dry_run: bool) -> Result<String, String> {
        let direnv = find_direnv();
        self.apply_with_direnv(dry_run, direnv.as_deref(), &[])
    }

    fn apply_with_direnv(
        &self,
        dry_run: bool,
        direnv: Option<&Path>,
        env_overrides: &[(&str, &std::ffi::OsStr)],
    ) -> Result<String, String> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        if dry_run {
            return Ok(self.preview());
        }
        let fd = fs::OpenOptions::new()
            .read(true)
            .custom_flags(crate::lock::O_NOFOLLOW_FLAG)
            .open(&self.path)
            .map_err(|e| e.to_string())?;
        let meta = fd.metadata().map_err(|e| e.to_string())?;
        if (meta.dev(), meta.ino()) != self.identity
            || Self::inspect(&self.path, self.stack)? != *self
        {
            return Err("Project changed. Rescan.".into());
        }
        let root = PathBuf::from(format!("/proc/self/fd/{}", fd.as_raw_fd()));
        let nix = root.join("devenv.nix");
        let env = root.join(".envrc");
        let content = render_devenv_nix(&self.stack);
        if !self.resume {
            create(&nix, &content)?;
        }
        verify(&nix, &content)?;
        let mut direnv_note: Option<String> = None;
        if !self.keep {
            create(&env, ENVRC_CONTENT)
                .map_err(|e| format!("devenv.nix retained. Rescan to retry .envrc: {e}"))?;
            verify(&env, ENVRC_CONTENT)?;
            if let Some(direnv) = direnv {
                let envrc_path = self.path.join(".envrc");
                match run_direnv_cmd(direnv, "allow", &envrc_path, env_overrides) {
                    Ok(()) => {
                        if verify(&env, ENVRC_CONTENT).is_err() {
                            let _ = run_direnv_cmd(direnv, "deny", &envrc_path, env_overrides);
                            return Err(
                                ".envrc changed during approval and was denied. Rescan.".into(),
                            );
                        }
                        direnv_note = Some(" and allowed direnv.".to_string());
                    }
                    Err(e) => {
                        direnv_note = Some(format!(" (direnv allow failed: {e})."));
                    }
                }
            }
        } else if !present(&env)? {
            return Err(".envrc disappeared. Rescan.".into());
        }
        Ok(format!(
            "Configured {}{}",
            self.path.display(),
            if self.keep {
                " (kept existing .envrc)."
            } else {
                direnv_note.as_deref().unwrap_or(".")
            }
        ))
    }
}

pub fn write_devenv_files(dir: &Path, stack: &DevStack, dry_run: bool) -> Result<String, String> {
    ProjectPlan::inspect(dir, *stack)?.apply(dry_run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_race_and_partial_retry() {
        let dir = std::env::temp_dir().join(format!("strata-plan-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let stack = DevStack::default();
        let plan = ProjectPlan::inspect(&dir, stack).unwrap();
        assert!(plan.apply(true).unwrap().contains("use devenv"));
        assert!(plan.preview().contains(ENVRC_CONTENT));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let gate = std::sync::Barrier::new(8);
        std::thread::scope(|s| {
            let workers: Vec<_> = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        gate.wait();
                        plan.apply(false)
                    })
                })
                .collect();
            assert_eq!(
                workers
                    .into_iter()
                    .map(|w| w.join().unwrap())
                    .filter(Result::is_ok)
                    .count(),
                1
            );
        });
        fs::remove_file(dir.join(".envrc")).unwrap();
        let retry = ProjectPlan::inspect(&dir, stack).unwrap();
        fs::write(dir.join("devenv.nix"), "user edit").unwrap();
        assert!(retry.apply(false).is_err());
        assert!(!dir.join(".envrc").exists());
        assert_eq!(
            fs::read_to_string(dir.join("devenv.nix")).unwrap(),
            "user edit"
        );
        fs::write(dir.join("devenv.nix"), render_devenv_nix(&stack)).unwrap();
        retry.apply(false).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join(".envrc")).unwrap(),
            ENVRC_CONTENT
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn inspection_rejects_oversized_files_without_full_read() {
        let dir = std::env::temp_dir().join(format!("strata-plan-large-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let nix = dir.join("devenv.nix");
        let stack = DevStack::default();
        fs::write(&nix, render_devenv_nix(&stack)).unwrap();
        let expected_len = render_devenv_nix(&stack).len() as u64;
        let file = fs::OpenOptions::new().write(true).open(&nix).unwrap();
        file.set_len(expected_len + 128 * 1024 * 1024).unwrap();
        let started = std::time::Instant::now();
        let err = ProjectPlan::inspect(&dir, stack).unwrap_err();
        assert!(err.contains("differs from preview"));
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn generated_envrc_activates_through_direnv() {
        let Some(direnv) = std::env::var_os("STRATA_TEST_DIRENV") else {
            return;
        };
        let direnv = PathBuf::from(direnv);
        let root = std::env::temp_dir().join(format!(
            "strata-plan-direnv-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let project = root.join("project");
        let existing = root.join("existing");
        let kept = root.join("kept");
        let bin = root.join("bin");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&existing).unwrap();
        fs::create_dir_all(&kept).unwrap();
        fs::create_dir_all(&bin).unwrap();
        let devenv = bin.join("devenv");
        fs::write(
            &devenv,
            "#!/bin/sh\ncase \"$1\" in\n  direnvrc) printf '%s\\n' 'use_devenv() { export STRATA_GENERATED_TOOL=active; }' ;;\n  *) exit 2 ;;\nesac\n",
        )
        .unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&devenv, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path_val = std::ffi::OsString::from(format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        ));
        let cfg_home = root.join(".config");
        let data_home = root.join(".local/share");
        let cache_home = root.join(".cache");
        let env_overrides: [(&str, &std::ffi::OsStr); 5] = [
            ("HOME", root.as_os_str()),
            ("XDG_CONFIG_HOME", cfg_home.as_os_str()),
            ("XDG_DATA_HOME", data_home.as_os_str()),
            ("XDG_CACHE_HOME", cache_home.as_os_str()),
            ("PATH", path_val.as_os_str()),
        ];

        let stack = DevStack {
            rust: true,
            ..Default::default()
        };
        let plan = ProjectPlan::inspect(&project, stack).unwrap();
        let msg = plan
            .apply_with_direnv(false, Some(&direnv), &env_overrides)
            .unwrap();
        assert!(msg.contains("allowed direnv"), "unexpected msg: {msg}");
        assert_eq!(
            fs::read_to_string(project.join(".envrc")).unwrap(),
            ENVRC_CONTENT
        );
        assert_eq!(
            direnv_status_with(&direnv, &project, &env_overrides),
            DirenvState::Allowed
        );
        let exec = Command::new(&direnv)
            .args(["exec", project.to_str().unwrap(), "sh", "-c"])
            .arg("test \"$STRATA_GENERATED_TOOL\" = active")
            .env("HOME", &root)
            .env("XDG_CONFIG_HOME", &cfg_home)
            .env("XDG_DATA_HOME", &data_home)
            .env("XDG_CACHE_HOME", &cache_home)
            .env("PATH", &path_val)
            .output()
            .unwrap();
        assert!(
            exec.status.success(),
            "generated .envrc failed to activate without manual direnv allow: {}",
            String::from_utf8_lossy(&exec.stderr)
        );

        fs::write(existing.join("devenv.nix"), "{ }\n").unwrap();
        fs::write(existing.join(".envrc"), ENVRC_CONTENT).unwrap();
        assert_eq!(
            direnv_status_with(&direnv, &existing, &env_overrides),
            DirenvState::Blocked
        );
        let stale = DirenvAllowPlan::inspect(&existing).unwrap();
        assert!(stale.preview().contains("use devenv"));
        fs::write(existing.join(".envrc"), "export CHANGED=1\n").unwrap();
        assert!(stale
            .apply_with_direnv(false, Some(&direnv), &env_overrides)
            .is_err());
        assert_eq!(
            direnv_status_with(&direnv, &existing, &env_overrides),
            DirenvState::Blocked
        );
        fs::write(existing.join(".envrc"), ENVRC_CONTENT).unwrap();
        let fresh = DirenvAllowPlan::inspect(&existing).unwrap();
        fresh
            .apply_with_direnv(true, Some(&direnv), &env_overrides)
            .unwrap();
        assert_eq!(
            direnv_status_with(&direnv, &existing, &env_overrides),
            DirenvState::Blocked
        );
        fresh
            .apply_with_direnv(false, Some(&direnv), &env_overrides)
            .unwrap();
        assert_eq!(
            direnv_status_with(&direnv, &existing, &env_overrides),
            DirenvState::Allowed
        );

        fs::write(kept.join(".envrc"), "# user custom envrc\n").unwrap();
        let keep_plan = ProjectPlan::inspect(&kept, stack).unwrap();
        assert!(keep_plan.keeps_envrc());
        keep_plan
            .apply_with_direnv(false, Some(&direnv), &env_overrides)
            .unwrap();
        assert_eq!(
            direnv_status_with(&direnv, &kept, &env_overrides),
            DirenvState::Blocked
        );

        let _ = fs::remove_dir_all(&root);
    }
    #[test]
    fn scan_distinguishes_recovery_custom_files_and_missing_tools() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let root = std::env::temp_dir().join(format!("strata-setup-{}", std::process::id()));
        let dir = root.join("project");
        fs::create_dir_all(&dir).unwrap();
        let project = scan_projects_dir(&root).pop().unwrap();
        assert_eq!(project.setup(), Setup::New);
        let envrc = dir.join(".envrc");
        let nix = dir.join("devenv.nix");
        fs::write(&envrc, "custom").unwrap();
        assert_eq!(project.setup(), Setup::KeepEnvrc);
        fs::write(&nix, "{}").unwrap();
        assert_eq!(project.setup(), Setup::Existing);
        fs::remove_file(&envrc).unwrap();
        assert_eq!(project.setup(), Setup::Manual);
        assert_eq!(fs::read_to_string(&nix).unwrap(), "{}");
        fs::write(&nix, render_devenv_nix(&project.detected)).unwrap();
        assert_eq!(project.setup(), Setup::Recover);
        symlink("missing", &envrc).unwrap();
        assert_eq!(project.setup(), Setup::Blocked);
        let tool = root.join("devenv");
        fs::write(&tool, "").unwrap();
        fs::create_dir(root.join("direnv")).unwrap();
        assert_eq!(missing_tools(root.as_os_str()), ["devenv", "direnv"]);
        fs::set_permissions(tool, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(missing_tools(root.as_os_str()), ["direnv"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn detects_markers_and_skips_hidden_and_symlinks() {
        let root = std::env::temp_dir().join(format!("strata-devenv-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let rs_dir = root.join("alpha-rust");
        let py_dir = root.join("beta-py-js");
        let hidden = root.join(".hidden");
        fs::create_dir_all(&rs_dir).unwrap();
        fs::create_dir_all(&py_dir).unwrap();
        fs::create_dir_all(&hidden).unwrap();
        fs::write(rs_dir.join("Cargo.toml"), "[package]\nname = \"a\"\n").unwrap();
        fs::write(rs_dir.join("devenv.nix"), "{ }\n").unwrap();
        fs::write(py_dir.join("pyproject.toml"), "").unwrap();
        fs::write(py_dir.join("package.json"), "{}").unwrap();
        fs::write(hidden.join("Cargo.toml"), "").unwrap();
        std::os::unix::fs::symlink(&rs_dir, root.join("link-proj")).unwrap();

        let projects = scan_projects_dir(&root);
        assert_eq!(projects.len(), 2);
        assert_eq!(projects[0].name, "alpha-rust");
        assert!(projects[0].detected.rust);
        assert!(projects[0].has_devenv);
        assert_eq!(projects[1].name, "beta-py-js");
        assert!(projects[1].detected.python);
        assert!(projects[1].detected.javascript);
        assert!(!projects[1].has_devenv);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn writes_devenv_without_overwriting_existing_files() {
        let dir = std::env::temp_dir().join(format!("strata-devenv-write-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(".envrc"), "# custom\n").unwrap();

        let stack = DevStack {
            rust: true,
            go: true,
            ..Default::default()
        };
        let msg = write_devenv_files(&dir, &stack, false).unwrap();
        assert!(msg.contains("kept existing .envrc"));
        let generated = fs::read_to_string(dir.join("devenv.nix")).unwrap();
        assert!(generated.contains("languages.rust.enable = true;"));
        assert!(generated.contains("languages.go.enable = true;"));
        assert!(!generated.contains("languages.python.enable = true;"));
        assert_eq!(
            fs::read_to_string(dir.join(".envrc")).unwrap(),
            "# custom\n"
        );

        // Existing files must survive retries.
        assert!(write_devenv_files(&dir, &stack, false).is_err());

        // Refuses symlinked directory
        let link = std::env::temp_dir().join(format!("strata-devenv-link-{}", std::process::id()));
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(write_devenv_files(&link, &stack, true).is_err());

        let _ = fs::remove_file(&link);
        let _ = fs::remove_dir_all(&dir);
    }
}
