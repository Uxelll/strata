//! Earlier states of the machine, all in one timeline.
//!
//! Two kinds of moment exist: snapshots of the keep, and the old roots that
//! `turn` files away. Both hold a tree laid out like `/`, so finding and
//! restoring a path works the same way for either.

use crate::boot::{Btrfs, Volumes, collect};
use crate::files::{self, Extent, copy, mirror_parent, stat, under};
use crate::rules::Rules;
use crate::{Layout, clock};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The newest entries of each kind that pruning never touches.
const ALWAYS_KEEP: usize = 3;
const LOW_SPACE_PERCENT: u64 = 10;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Snapshot,
    OldRoot,
}

impl Kind {
    const ALL: [Kind; 2] = [Kind::Snapshot, Kind::OldRoot];

    fn dir(self) -> &'static str {
        match self {
            Kind::Snapshot => "past/keeps",
            Kind::OldRoot => "past/roots",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Kind::Snapshot => "snapshot",
            Kind::OldRoot => "old root",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Moment {
    pub id: String,
    pub time: i64,
    pub kind: Kind,
    pub note: String,
    pub path: PathBuf,
}

/// All moments, newest first.
pub fn timeline(pool: &Path) -> Vec<Moment> {
    let mut all = Vec::new();
    for kind in Kind::ALL {
        for entry in fs::read_dir(pool.join(kind.dir())).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(time) = clock::parse_stamp(&name) else { continue };
            let (id, note) = name.split_at(15);
            all.push(Moment {
                id: id.into(),
                time,
                kind,
                note: note.trim_start_matches('-').replace('-', " "),
                path: entry.path(),
            });
        }
    }
    all.sort_by_key(|m| std::cmp::Reverse(m.time));
    all
}

pub fn snapshot(at: &Layout, rules: &Rules, note: &str) -> io::Result<(PathBuf, Vec<String>)> {
    let problems = collect(rules, at, false);
    let dir = at.pool.join(Kind::Snapshot.dir());
    fs::create_dir_all(&dir)?;
    let words: Vec<&str> = note.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let suffix: String = words.iter().flat_map(|w| ["-", w]).collect::<String>().chars().take(60).collect();
    let target = clock::unused_name(&dir, &suffix);
    let source = at.pool.join("keep");
    let args: [&OsStr; 5] =
        ["subvolume".as_ref(), "snapshot".as_ref(), "-r".as_ref(), source.as_ref(), target.as_ref()];
    files::run("btrfs", &args)?;
    Ok((target, problems))
}

#[derive(Clone, Debug)]
pub struct Version {
    pub moment: Moment,
    pub extent: Extent,
}

/// Distinct earlier versions of a path, newest first. Moments with the same
/// content are reported once, under the newest of them.
pub fn versions(pool: &Path, path: &Path) -> Vec<Version> {
    let mut found: Vec<Version> = Vec::new();
    for moment in timeline(pool) {
        let real = under(&moment.path, path);
        if stat(&real).is_none() {
            continue;
        }
        let extent = Extent::of(&real, &|_| false);
        // An empty directory is usually the mount point of a kept one.
        let is_repeat = found.iter().any(|v| v.extent == extent);
        if extent.files > 0 && !is_repeat {
            found.push(Version { moment, extent });
        }
    }
    found
}

/// Puts an earlier version back. Whatever is there now is moved aside, never
/// overwritten. Returns where it went.
pub fn restore(from: &Moment, path: &Path, to: &Path) -> io::Result<Option<PathBuf>> {
    let source = under(&from.path, path);
    if path == to {
        mirror_parent(&from.path, Path::new("/"), path)?;
    }
    // Copy first, so that a full disk leaves the current version in place.
    let suffixed = |suffix: &str| {
        let mut name = to.file_name().unwrap_or_default().to_owned();
        name.push(suffix);
        to.with_file_name(name)
    };
    let incoming = suffixed(".ebb-restoring");
    if stat(&incoming).is_some() {
        return Err(io::Error::other(format!(
            "{} is left over from an interrupted restore; remove it first",
            incoming.display()
        )));
    }
    copy(&source, &incoming, false)?;
    let aside = stat(to).map(|_| suffixed(&format!(".before-{}", clock::stamp(clock::now()))));
    if let Some(aside) = &aside
        && let Err(e) = fs::rename(to, aside)
    {
        discard(&incoming);
        return Err(match e.kind() {
            io::ErrorKind::ResourceBusy => io::Error::other(format!(
                "{0} is a kept directory and in use; restore something inside it, or use --to",
                to.display()
            )),
            _ => e,
        });
    }
    fs::rename(&incoming, to)?;
    Ok(aside)
}

fn discard(path: &Path) {
    let _ = if files::is_real_dir(path) { fs::remove_dir_all(path) } else { fs::remove_file(path) };
}

pub fn free_percent(path: &Path) -> io::Result<u64> {
    let args: [&OsStr; 4] = ["-f".as_ref(), "-c".as_ref(), "%a %b".as_ref(), path.as_ref()];
    let text = files::run("stat", &args)?;
    let mut numbers = text.split_whitespace().filter_map(|n| n.parse::<u64>().ok());
    match (numbers.next(), numbers.next()) {
        (Some(free), Some(total)) if total > 0 => Ok(free * 100 / total),
        _ => Err(io::Error::other("cannot read free space")),
    }
}

/// Removes moments older than `days`, and more if the disk is nearly full.
pub fn tidy(pool: &Path, days: i64) -> io::Result<Vec<Moment>> {
    let (old, mut recent) = expired(timeline(pool), clock::now() - days * 86400);
    let mut removed = Vec::new();
    for moment in old {
        Btrfs.delete(&moment.path)?;
        removed.push(moment);
    }
    while free_percent(pool)? < LOW_SPACE_PERCENT {
        let Some(moment) = recent.pop() else { break };
        Btrfs.delete(&moment.path)?;
        // Space is freed in the background. Wait, or this would delete too much.
        files::run("btrfs", &["subvolume".as_ref(), "sync".as_ref(), pool.as_os_str()])?;
        removed.push(moment);
    }
    Ok(removed)
}

/// Splits prunable moments into (expired, still recent), leaving out the ones
/// that are always kept. Both stay newest first.
fn expired(timeline: Vec<Moment>, cutoff: i64) -> (Vec<Moment>, Vec<Moment>) {
    let mut seen = [0usize; 2];
    timeline
        .into_iter()
        .filter(|m| {
            seen[m.kind as usize] += 1;
            seen[m.kind as usize] > ALWAYS_KEEP
        })
        .partition(|m| m.time < cutoff)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::testing::Scratch;

    #[test]
    fn timeline_merges_kinds_and_versions_skip_repeats() {
        let t = Scratch::new();
        t.write("past/roots/20260101-000000/var/x", "one");
        t.write("past/keeps/20260102-000000-before-switch/var/x", "longer");
        t.write("past/roots/20260103-000000/other", "");
        t.write("past/roots/lost+found/x", "");
        let line = timeline(&t.0);
        assert_eq!(line.len(), 3);
        assert_eq!((line[1].kind, line[1].note.as_str()), (Kind::Snapshot, "before switch"));
        let v = versions(&t.0, Path::new("/var/x"));
        assert_eq!(v.iter().map(|v| v.extent.bytes).collect::<Vec<_>>(), [6, 3]);
    }

    #[test]
    fn restore_moves_the_current_version_aside() {
        let t = Scratch::new();
        t.write("past/roots/20260101-000000/doc", "old");
        t.write("doc", "new");
        let m = timeline(&t.0).remove(0);
        let aside = restore(&m, Path::new("/doc"), &t.0.join("doc")).unwrap().unwrap();
        assert_eq!(t.read("doc").as_deref(), Some("old"));
        assert_eq!(fs::read_to_string(aside).unwrap(), "new");
    }

    #[test]
    fn pruning_spares_the_newest_of_each_kind() {
        let moment =
            |time, kind| Moment { id: String::new(), time, kind, note: String::new(), path: PathBuf::new() };
        let mut all: Vec<_> = (0..5).rev().map(|t| moment(t, Kind::OldRoot)).collect();
        all.push(moment(0, Kind::Snapshot));
        let (old, recent) = expired(all, 1);
        assert_eq!(old.iter().map(|m| m.time).collect::<Vec<_>>(), [0]);
        assert_eq!(recent.iter().map(|m| m.time).collect::<Vec<_>>(), [1]);
    }
}
