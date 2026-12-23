//! The two steps that run in the initrd.
//!
//! `turn` runs before the root is mounted. It prepares a complete new root next
//! to the current one, then swaps them by renaming, so a power cut at any point
//! leaves either the old root or a finished new one. The old root is filed away
//! as history, not deleted.
//!
//! `bind` runs once the new root is mounted and connects the kept directories.
//!
//! Kept files are copied rather than bind-mounted, because programs replace files
//! by renaming and that fails on a mount point. `turn` collects them from the old
//! root, which works even after a crash.

use crate::files::{self, copy, is_real_dir, mirror_dir, mirror_parent, stat, under};
use crate::rules::{Rules, read_list, write_list};
use crate::{Layout, clock};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Subvolume operations, separate so that `turn` can be tested without btrfs.
pub trait Volumes {
    fn create(&self, path: &Path) -> io::Result<()>;
    fn delete(&self, path: &Path) -> io::Result<()>;
}

pub struct Btrfs;

impl Volumes for Btrfs {
    fn create(&self, path: &Path) -> io::Result<()> {
        files::run("btrfs", &["subvolume".as_ref(), "create".as_ref(), path.as_os_str()]).map(drop)
    }
    fn delete(&self, path: &Path) -> io::Result<()> {
        let args = ["subvolume".as_ref(), "delete".as_ref(), "--recursive".as_ref(), path.as_os_str()];
        files::run("btrfs", &args).map(drop)
    }
}

/// Problems with single entries are returned instead of raised: they must not
/// stop the machine from booting, and the old root still has the data.
pub fn turn(pool: &Path, declared: &Path, vol: &dyn Volumes) -> io::Result<Vec<String>> {
    let (root, next) = (pool.join("root"), pool.join("root.new"));
    if next.exists() {
        if !root.exists() {
            // Interrupted between the two renames below: the new root is complete.
            fs::rename(&next, &root)?;
            return Ok(vec!["finished an interrupted turn".into()]);
        }
        vol.delete(&next)?;
    }

    let keep = pool.join("keep");
    let at = Layout { live: root.clone(), keep: keep.clone(), pool: pool.into(), declared: declared.into() };
    let rules = Rules::load(&at)?;
    let mut problems = Vec::new();
    if root.exists() {
        problems.extend(collect(&rules, &at, true));
    }

    vol.create(&next)?;
    for k in rules.outermost() {
        let source = under(&keep, &k.path);
        if stat(&source).is_some_and(|m| !m.is_dir()) {
            let planted = mirror_parent(&keep, &next, &k.path)
                .and_then(|()| copy(&source, &under(&next, &k.path), false));
            note(&mut problems, &k.path, planted);
        }
    }

    if root.exists() {
        let roots = pool.join("past/roots");
        fs::create_dir_all(&roots)?;
        fs::rename(&root, clock::unused_name(&roots, ""))?;
    }
    fs::rename(&next, &root)?;
    Ok(problems)
}

/// Brings kept paths from `at.live` into the keep.
///
/// Directories are only taken when `at.live` is no longer in use. A running
/// system would go on writing to the original and the copy would be stale.
pub fn collect(rules: &Rules, at: &Layout, directories: bool) -> Vec<String> {
    let bound = read_list(&at.user_list("bound")).unwrap_or_default();
    let mut problems = Vec::new();
    for k in rules.outermost() {
        let (from, to) = (under(&at.live, &k.path), under(&at.keep, &k.path));
        let Some(new) = stat(&from) else { continue };
        let old = stat(&to);
        let result = if new.is_file() {
            // A crash can leave a file truncated. Never let that replace content.
            let truncated = new.len() == 0 && old.as_ref().is_some_and(|m| m.len() > 0);
            if truncated || old.is_some_and(|m| m.is_dir()) {
                continue;
            }
            mirror_parent(&at.live, &at.keep, &k.path).and_then(|()| files::replace_file(&from, &to))
        } else if new.is_dir() && directories {
            // A bound directory already lived in the keep; what is left in the
            // old root is just its mount point.
            if bound.iter().any(|b| Path::new(b) == k.path) || old.is_some_and(|m| !m.is_dir()) {
                continue;
            }
            mirror_parent(&at.live, &at.keep, &k.path).and_then(|()| copy(&from, &to, false))
        } else {
            continue;
        };
        note(&mut problems, &k.path, result);
    }
    problems
}

pub fn bind(at: &Layout) -> io::Result<Vec<String>> {
    let rules = Rules::load(at)?;
    let (mut problems, mut bound) = (Vec::new(), Vec::new());
    for k in rules.outermost() {
        let source = under(&at.keep, &k.path);
        if k.is_dir && stat(&source).is_none() {
            note(&mut problems, &k.path, mirror_dir(&at.live, &at.keep, &k.path));
        }
        if is_real_dir(&source) {
            let target: PathBuf = under(&at.live, &k.path);
            let result = mirror_dir(&at.keep, &at.live, &k.path).and_then(|()| files::bind(&source, &target));
            if result.is_ok() {
                bound.push(k.path.display().to_string());
            }
            note(&mut problems, &k.path, result);
        }
    }
    write_list(&at.user_list("bound"), &bound)?;
    Ok(problems)
}

fn note(problems: &mut Vec<String>, path: &Path, result: io::Result<()>) {
    if let Err(e) = result {
        problems.push(format!("{}: {e}", path.display()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::testing::Scratch;

    struct Plain;
    impl Volumes for Plain {
        fn create(&self, path: &Path) -> io::Result<()> {
            fs::create_dir(path)
        }
        fn delete(&self, path: &Path) -> io::Result<()> {
            fs::remove_dir_all(path)
        }
    }

    fn pool(declared: &str) -> Scratch {
        let t = Scratch::new();
        t.write("declared/keep", declared);
        t.write("pool/keep/.ebb/keep", "");
        t
    }
    fn turn_it(t: &Scratch) -> Vec<String> {
        turn(&t.0.join("pool"), &t.0.join("declared"), &Plain).unwrap()
    }
    fn past(t: &Scratch) -> Vec<PathBuf> {
        let mut v: Vec<_> = fs::read_dir(t.0.join("pool/past/roots"))
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    #[test]
    fn unkept_files_leave_the_root_but_stay_in_history() {
        let t = pool("/etc/id\n");
        t.write("pool/root/etc/id", "me");
        t.write("pool/root/var/lib/app/db", "oops");
        assert!(turn_it(&t).is_empty());
        assert_eq!(t.read("pool/root/etc/id").as_deref(), Some("me"));
        assert_eq!(t.read("pool/root/var/lib/app/db"), None);
        assert_eq!(fs::read_to_string(past(&t)[0].join("var/lib/app/db")).unwrap(), "oops");
    }

    #[test]
    fn first_boot_has_no_history() {
        let t = pool("");
        turn_it(&t);
        assert!(t.0.join("pool/root").is_dir());
        assert!(past(&t).is_empty());
    }

    #[test]
    fn changed_files_are_collected_but_truncated_ones_are_not() {
        let t = pool("/etc/a\n/etc/b\n");
        t.write("pool/keep/etc/a", "old");
        t.write("pool/keep/etc/b", "good");
        t.write("pool/root/etc/a", "new");
        t.write("pool/root/etc/b", "");
        turn_it(&t);
        assert_eq!(t.read("pool/root/etc/a").as_deref(), Some("new"));
        assert_eq!(t.read("pool/root/etc/b").as_deref(), Some("good"));
    }

    #[test]
    fn newly_declared_directory_is_merged_and_a_bound_one_is_left_alone() {
        let t = pool("/var/lib/new/\n/var/lib/old/\n");
        t.write("pool/keep/.ebb/bound", "/var/lib/old\n");
        t.write("pool/keep/var/lib/new/child", "kept earlier");
        t.write("pool/keep/var/lib/old/x", "current");
        t.write("pool/root/var/lib/new/data", "live");
        t.write("pool/root/var/lib/old/x", "stale");
        turn_it(&t);
        assert_eq!(t.read("pool/keep/var/lib/new/data").as_deref(), Some("live"));
        assert_eq!(t.read("pool/keep/var/lib/new/child").as_deref(), Some("kept earlier"));
        assert_eq!(t.read("pool/keep/var/lib/old/x").as_deref(), Some("current"));
    }

    #[test]
    fn interrupted_turns_recover() {
        // Cut off while preparing: the half-made root is discarded.
        let t = pool("");
        t.write("pool/root/a", "live");
        t.write("pool/root.new/junk", "half");
        turn_it(&t);
        assert_eq!(t.read("pool/root/junk"), None);
        assert_eq!(past(&t).len(), 1);

        // Cut off between the renames: the finished root is used.
        let t = pool("");
        t.write("pool/root.new/ready", "yes");
        turn_it(&t);
        assert_eq!(t.read("pool/root/ready").as_deref(), Some("yes"));
    }
}
