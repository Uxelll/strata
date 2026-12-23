//! What is kept and what is ignored.
//!
//! Rules come from two places with the same one-path-per-line format: the lists
//! the NixOS module generates (`/etc/ebb`) and the lists the user edits through
//! the CLI (`/keep/.ebb`). A trailing slash marks a path known to be a directory,
//! which lets it be created before anything has written to it.

use crate::Layout;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Keep {
    pub path: PathBuf,
    pub is_dir: bool,
    pub declared: bool,
}

#[derive(Default, Debug)]
pub struct Rules {
    pub keeps: Vec<Keep>,
    ignores: Vec<PathBuf>,
}

impl Rules {
    pub fn load(at: &Layout) -> io::Result<Rules> {
        let mut rules = Rules::default();
        for (file, declared) in [(at.declared.join("keep"), true), (at.user_list("keep"), false)] {
            for line in read_list(&file)? {
                rules.add_keep(&line, declared);
            }
        }
        for file in [at.declared.join("ignore"), at.user_list("ignore")] {
            rules.ignores.extend(read_list(&file)?.into_iter().map(PathBuf::from));
        }
        Ok(rules)
    }

    /// Entries that are not absolute, normalised paths are skipped: they would
    /// escape the tree when joined onto another root.
    pub fn add_keep(&mut self, line: &str, declared: bool) {
        let path = PathBuf::from(line);
        if is_clean(&path) && !self.keeps.iter().any(|k| k.path == path) {
            self.keeps.push(Keep {
                is_dir: line.ends_with('/'),
                path: path.components().collect(),
                declared,
            });
        }
    }

    /// The outermost kept paths. Nested entries add nothing, so they are left out.
    pub fn outermost(&self) -> impl Iterator<Item = &Keep> {
        self.keeps.iter().filter(|k| {
            !self.keeps.iter().any(|other| other.path != k.path && k.path.starts_with(&other.path))
        })
    }

    pub fn kept_by(&self, path: &Path) -> Option<&Keep> {
        self.keeps.iter().find(|k| path.starts_with(&k.path))
    }

    pub fn is_ignored(&self, path: &Path) -> bool {
        self.ignores.iter().any(|pattern| matches(pattern, path) == Match::Inside)
    }

    /// Whether a rule applies to something below `path`, so it can't be
    /// treated as one unit.
    pub fn splits(&self, path: &Path) -> bool {
        self.keeps.iter().any(|k| k.path.starts_with(path))
            || self.ignores.iter().any(|pattern| matches(pattern, path) == Match::Above)
    }
}

pub fn is_clean(path: &Path) -> bool {
    path.is_absolute()
        && path.components().count() > 1
        && path.components().skip(1).all(|c| matches!(c, Component::Normal(_)))
}

pub fn read_list(file: &Path) -> io::Result<Vec<String>> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(String::from)
            .collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(io::Error::new(e.kind(), format!("{}: {e}", file.display()))),
    }
}

pub fn write_list(file: &Path, lines: &[String]) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("new");
    let mut out = fs::File::create(&tmp)?;
    for line in lines {
        io::Write::write_all(&mut out, format!("{line}\n").as_bytes())?;
    }
    out.sync_all()?;
    fs::rename(tmp, file)
}

#[derive(PartialEq, Debug)]
enum Match {
    /// `path` is the pattern's target, or below it.
    Inside,
    /// `path` is a parent of something the pattern could match.
    Above,
    No,
}

/// Component-wise prefix match, where `*` stands for any run of characters
/// within one component.
fn matches(pattern: &Path, path: &Path) -> Match {
    let (mut want, mut have) = (pattern.components(), path.components());
    loop {
        match (want.next(), have.next()) {
            (None, _) => return Match::Inside,
            (Some(_), None) => return Match::Above,
            (Some(w), Some(h)) => {
                if !glob(w.as_os_str().as_encoded_bytes(), h.as_os_str().as_encoded_bytes()) {
                    return Match::No;
                }
            }
        }
    }
}

fn glob(pattern: &[u8], text: &[u8]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some((b'*', rest)) => (0..=text.len()).any(|i| glob(rest, &text[i..])),
        Some((c, rest)) => text.first() == Some(c) && glob(rest, &text[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(keeps: &[&str], ignores: &[&str]) -> Rules {
        let mut r = Rules { ignores: ignores.iter().map(PathBuf::from).collect(), ..Default::default() };
        keeps.iter().for_each(|k| r.add_keep(k, false));
        r
    }

    #[test]
    fn unsafe_entries_are_dropped() {
        assert!(rules(&["/", "relative", "/a/../b", ""], &[]).keeps.is_empty());
    }

    #[test]
    fn nested_keeps_collapse_to_the_outermost() {
        let r = rules(&["/home/a/x", "/home/", "/homework"], &[]);
        let got: Vec<_> = r.outermost().map(|k| k.path.to_str().unwrap()).collect();
        assert_eq!(got, ["/home", "/homework"]);
        assert!(r.kept_by(Path::new("/home/b")).is_some());
        assert!(r.kept_by(Path::new("/var")).is_none());
    }

    #[test]
    fn ignore_patterns_match_whole_components() {
        let r = rules(&[], &["/home/*/.cache", "/etc/pass*"]);
        assert!(r.is_ignored(Path::new("/home/a/.cache/x")));
        assert!(!r.is_ignored(Path::new("/home/a/.cached")));
        assert!(r.is_ignored(Path::new("/etc/passwd-")));
        assert!(r.splits(Path::new("/home/a")));
        assert!(!r.splits(Path::new("/var")));
    }
}
