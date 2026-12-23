//! Changing what is kept on the running system.

use crate::files::{self, copy, is_real_dir, is_system_link, mirror_parent, stat, under};
use crate::rules::{Rules, is_clean, read_list, write_list};
use crate::{Layout, clock};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Top-level directories that are rebuilt at boot or live elsewhere.
const NOT_STATE: [&str; 13] =
    ["nix", "boot", "dev", "proc", "sys", "run", "keep", ".ebb", "usr", "bin", "lib", "lib64", "tmp"];

#[derive(Debug, PartialEq)]
pub enum Kept {
    /// Safe from now on. Lists processes that still write to the old copy.
    Now {
        in_use: Vec<String>,
    },
    Already(PathBuf),
}

/// An absolute path with symlinks resolved in everything but the last part.
pub fn resolve(arg: &str) -> io::Result<PathBuf> {
    let path = std::path::absolute(arg)?;
    let name = path.file_name().ok_or_else(|| io::Error::other("that is not something to act on"))?;
    // The parent may be gone, which is a normal reason to look into history.
    let parent = path.parent().unwrap_or(Path::new("/"));
    let resolved = fs::canonicalize(parent).unwrap_or_else(|_| parent.into()).join(name);
    if is_clean(&resolved) {
        Ok(resolved)
    } else {
        Err(io::Error::other(format!("{arg}: not a usable path")))
    }
}

pub fn keep(at: &Layout, path: &Path) -> io::Result<Kept> {
    let rules = Rules::load(at)?;
    if let Some(k) = rules.kept_by(path) {
        return Ok(Kept::Already(k.path.clone()));
    }
    let fail = |why: &str| Err(io::Error::other(format!("{}: {why}", path.display())));
    let top = path.components().nth(1).map(|c| c.as_os_str().to_owned()).unwrap_or_default();
    if path == Path::new("/etc") || NOT_STATE.iter().any(|n| top == *n) {
        return fail("NixOS manages this directory, it can't be kept");
    }
    let Some(meta) = stat(path) else { return fail("does not exist") };
    if is_system_link(path) {
        return fail("NixOS generates this from your configuration");
    }
    if !meta.is_file() && !meta.is_dir() {
        return fail("only files and directories can be kept (for a symlink, keep its target)");
    }

    // Dropped since the last boot: the data never left the keep.
    let bound = read_list(&at.user_list("bound"))?;
    let still_bound = bound.iter().any(|b| path.starts_with(b));
    let mut in_use = Vec::new();
    if !still_bound {
        let mounts = files::mount_points()?;
        if let Some(m) = mounts.iter().find(|m| m.as_path() != Path::new("/") && path.starts_with(m)) {
            return fail(&format!("is on another filesystem ({}) and survives reboots already", m.display()));
        }
        mirror_parent(&at.live, &at.keep, path)?;
        let stored = under(&at.keep, path);
        // Data left behind by an earlier drop must not mix with the current data.
        // With a kept path below it, the directory is in use and stays.
        if stat(&stored).is_some() && !rules.keeps.iter().any(|k| k.path.starts_with(path)) {
            let shelf = at.user_list("replaced");
            fs::create_dir_all(&shelf)?;
            let name = path.to_string_lossy().replace('/', "-");
            fs::rename(&stored, clock::unused_name(&shelf, &name))?;
        }
        if meta.is_dir() {
            in_use = users_of(path);
            copy(path, &stored, mounts.iter().any(|m| m.starts_with(path)))?;
            files::bind(&stored, path)?;
            add_line(at, "bound", &path.display().to_string())?;
        } else {
            files::replace_file(path, &stored)?;
        }
    }
    let slash = if meta.is_dir() { "/" } else { "" };
    add_line(at, "keep", &format!("{}{slash}", path.display()))?;
    Ok(Kept::Now { in_use })
}

/// Stops keeping a path. Its data stays in the keep; returns where.
pub fn drop_path(at: &Layout, path: &Path) -> io::Result<Option<PathBuf>> {
    let rules = Rules::load(at)?;
    let fail = |why: String| Err(io::Error::other(format!("{}: {why}", path.display())));
    match rules.kept_by(path) {
        None => return fail("is not kept".into()),
        Some(k) if k.path != path => return fail(format!("is kept as part of {}", k.path.display())),
        Some(k) if k.declared => {
            return fail("is kept by your NixOS configuration; add it to `ebb.forget` there".into());
        }
        Some(_) => {}
    }
    let file = at.user_list("keep");
    let mut lines = read_list(&file)?;
    lines.retain(|l| l.trim_end_matches('/') != path.to_string_lossy());
    write_list(&file, &lines)?;
    let stored = under(&at.keep, path);
    Ok((stat(&stored).is_some()).then_some(stored))
}

pub fn ignore(at: &Layout, path: &Path) -> io::Result<()> {
    add_line(at, "ignore", &path.display().to_string())
}

fn add_line(at: &Layout, list: &str, line: &str) -> io::Result<()> {
    if line.contains('\n') {
        return Err(io::Error::other("paths with line breaks are not supported"));
    }
    let file = at.user_list(list);
    let mut lines = read_list(&file)?;
    if !lines.iter().any(|l| l == line) {
        lines.push(line.into());
        write_list(&file, &lines)?;
    }
    Ok(())
}

/// Processes with open files below `path`, as "name (pid)".
fn users_of(path: &Path) -> Vec<String> {
    let mut users = Vec::new();
    for process in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let dir = process.path();
        if !is_real_dir(&dir.join("fd")) {
            continue;
        }
        let holds = fs::read_dir(dir.join("fd"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|fd| fs::read_link(fd.path()).is_ok_and(|target| target.starts_with(path)));
        if holds {
            let name = fs::read_to_string(dir.join("comm")).unwrap_or_default();
            users.push(format!("{} ({})", name.trim(), process.file_name().to_string_lossy()));
        }
    }
    users
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::testing::Scratch;

    fn layout(t: &Scratch) -> Layout {
        Layout { keep: t.0.join("keep"), declared: t.0.join("declared"), ..Default::default() }
    }

    #[test]
    fn system_paths_are_refused() {
        let t = Scratch::new();
        for p in ["/etc", "/nix/store", "/proc/1", "/run/x", "/no/such/thing"] {
            assert!(keep(&layout(&t), Path::new(p)).is_err(), "{p}");
        }
    }

    #[test]
    fn dropping_explains_itself() {
        let t = Scratch::new();
        t.write("declared/keep", "/var/log/\n");
        t.write("keep/.ebb/keep", "/srv/data/\n/srv/other\n");
        let at = layout(&t);
        let why = |p| drop_path(&at, Path::new(p)).unwrap_err().to_string();
        assert!(why("/var/log").contains("ebb.forget"));
        assert!(why("/srv/data/x").contains("part of /srv/data"));
        assert!(why("/opt").contains("not kept"));
        assert_eq!(drop_path(&at, Path::new("/srv/data")).unwrap(), None);
        assert_eq!(t.read("keep/.ebb/keep").as_deref(), Some("/srv/other\n"));
    }
}
