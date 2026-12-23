//! Filesystem helpers. Copies, mounts and subvolumes are delegated to `cp`,
//! `mount` and `btrfs`, which already get ownership, xattrs and reflinks right.

use std::ffi::OsStr;
use std::fs::{self, DirBuilder, Metadata};
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt, chown};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn run<S: AsRef<OsStr>>(program: &str, args: &[S]) -> io::Result<String> {
    let out = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| io::Error::new(e.kind(), format!("cannot run {program}: {e}")))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(io::Error::other(format!("{program}: {}", why.trim())))
}

/// `path` as it appears below another root.
pub fn under(root: &Path, path: &Path) -> PathBuf {
    root.join(path.strip_prefix("/").unwrap_or(path))
}

pub fn stat(path: &Path) -> Option<Metadata> {
    fs::symlink_metadata(path).ok()
}

pub fn is_real_dir(path: &Path) -> bool {
    stat(path).is_some_and(|m| m.is_dir())
}

/// Links into the store, or into directories NixOS builds at activation, are
/// recreated by the system and never count as state.
pub fn is_system_link(path: &Path) -> bool {
    fs::read_link(path)
        .is_ok_and(|t| ["/nix/store", "/etc/static", "/run", "/proc"].iter().any(|p| t.starts_with(p)))
}

/// Copies a file or merges a directory, keeping every attribute.
pub fn copy(from: &Path, to: &Path, one_filesystem: bool) -> io::Result<()> {
    let mut args: Vec<&OsStr> = vec!["-a".as_ref(), "--reflink=auto".as_ref(), "-T".as_ref()];
    if one_filesystem {
        args.push("-x".as_ref());
    }
    args.extend(["--".as_ref(), from.as_os_str(), to.as_os_str()]);
    run("cp", &args).map(drop)
}

/// Replaces a file without ever exposing a half-written one.
pub fn replace_file(from: &Path, to: &Path) -> io::Result<()> {
    let mut name = to.file_name().unwrap_or_default().to_owned();
    name.push(".ebb-new");
    let tmp = to.with_file_name(name);
    copy(from, &tmp, false)?;
    fs::rename(tmp, to)
}

/// Creates `path` below `to`, giving each new directory the owner and mode it
/// has below `from`. This is why keep rules never have to spell out ownership.
pub fn mirror_dir(from: &Path, to: &Path, path: &Path) -> io::Result<()> {
    let ancestors: Vec<&Path> = path.ancestors().collect();
    for dir in ancestors.into_iter().rev().filter(|d| d.parent().is_some()) {
        let target = under(to, dir);
        if target.is_dir() {
            continue;
        }
        let model = fs::metadata(under(from, dir)).ok().filter(|m| m.is_dir());
        // systemd refuses to use its private state directory unless it is 0700.
        let fallback = if dir.ends_with("var/lib/private") { 0o700 } else { 0o755 };
        DirBuilder::new().mode(0o700).create(&target)?;
        if let Some(m) = &model {
            chown(&target, Some(m.uid()), Some(m.gid()))?;
        }
        let mode = model.map_or(fallback, |m| m.mode() & 0o7777);
        fs::set_permissions(&target, fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

pub fn mirror_parent(from: &Path, to: &Path, path: &Path) -> io::Result<()> {
    path.parent().map_or(Ok(()), |p| mirror_dir(from, to, p))
}

pub fn bind(from: &Path, to: &Path) -> io::Result<()> {
    run("mount", &["--bind".as_ref(), from.as_os_str(), to.as_os_str()]).map(drop)
}

/// Current mount points. Used instead of device numbers because a nested btrfs
/// subvolume has its own device number without being a separate filesystem.
pub fn mount_points() -> io::Result<Vec<PathBuf>> {
    let mut text = String::new();
    fs::File::open("/proc/self/mountinfo")?.read_to_string(&mut text)?;
    Ok(text.lines().filter_map(|l| l.split(' ').nth(4)).map(unescape).collect())
}

/// Undoes the kernel's `\040`-style escaping.
fn unescape(field: &str) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    let (raw, mut out, mut i) = (field.as_bytes(), Vec::new(), 0);
    while i < raw.len() {
        let octal = (raw[i] == b'\\')
            .then(|| field.get(i + 1..i + 4))
            .flatten()
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        out.push(octal.unwrap_or(raw[i]));
        i += if octal.is_some() { 4 } else { 1 };
    }
    PathBuf::from(std::ffi::OsString::from_vec(out))
}

/// Size, file count and newest change of everything below a path.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Extent {
    pub files: u64,
    pub bytes: u64,
    pub newest: i64,
}

impl Extent {
    pub fn of(path: &Path, skip: &dyn Fn(&Path) -> bool) -> Extent {
        let mut total = Extent::default();
        total.add(path, skip);
        total
    }

    fn add(&mut self, path: &Path, skip: &dyn Fn(&Path) -> bool) {
        let Some(meta) = stat(path) else { return };
        if meta.is_dir() {
            for entry in fs::read_dir(path).into_iter().flatten().flatten() {
                let child = entry.path();
                if !skip(&child) {
                    self.add(&child, skip);
                }
            }
        } else if meta.is_file() || (meta.is_symlink() && !is_system_link(path)) {
            self.files += 1;
            self.bytes += meta.len();
            self.newest = self.newest.max(meta.mtime());
        }
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A scratch directory removed on drop.
    pub struct Scratch(pub PathBuf);

    impl Scratch {
        pub fn new() -> Scratch {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("ebb-test-{}-{id}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
        pub fn write(&self, path: &str, text: &str) {
            let p = self.0.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        pub fn read(&self, path: &str) -> Option<String> {
            fs::read_to_string(self.0.join(path)).ok()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn mirrored_parents_copy_modes() {
        let t = Scratch::new();
        fs::create_dir_all(t.0.join("a/home/me")).unwrap();
        fs::set_permissions(t.0.join("a/home/me"), fs::Permissions::from_mode(0o710)).unwrap();
        fs::create_dir(t.0.join("b")).unwrap();
        mirror_dir(&t.0.join("a"), &t.0.join("b"), Path::new("/home/me/new")).unwrap();
        let mode = |p: &str| stat(&t.0.join(p)).unwrap().mode() & 0o777;
        assert_eq!((mode("b/home/me"), mode("b/home/me/new")), (0o710, 0o755));
    }

    #[test]
    fn mountinfo_escapes_are_decoded() {
        assert_eq!(unescape(r"/mnt/my\040disk\134x"), PathBuf::from(r"/mnt/my disk\x"));
    }
}
