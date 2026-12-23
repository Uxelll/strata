//! What the running root holds that the next boot will not bring back.

use crate::files::{self, Extent, stat, under};
use crate::rules::Rules;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Directories that only group other things. Reporting one of these as a whole
/// would say nothing, so the scan looks inside.
const CONTAINERS: [&str; 10] =
    ["/", "/etc", "/var", "/var/lib", "/var/lib/private", "/home", "/root", "/srv", "/opt", "/usr"];
const HOME_CONTAINERS: [&str; 5] = [".config", ".local", ".local/share", ".local/state", ".cache"];

#[derive(Clone, Debug)]
pub struct Unit {
    pub path: PathBuf,
    pub is_dir: bool,
    pub extent: Extent,
}

pub struct Scanner<'a> {
    pub root: &'a Path,
    pub rules: &'a Rules,
    pub mounts: HashSet<PathBuf>,
}

impl<'a> Scanner<'a> {
    pub fn new(root: &'a Path, rules: &'a Rules) -> std::io::Result<Scanner<'a>> {
        Ok(Scanner { root, rules, mounts: files::mount_points()?.into_iter().collect() })
    }

    /// Everything that would be lost, largest first.
    pub fn scan(&self) -> Vec<Unit> {
        let mut units = Vec::new();
        self.descend(Path::new("/"), &mut units);
        units.sort_by(|a, b| b.extent.bytes.cmp(&a.extent.bytes).then_with(|| a.path.cmp(&b.path)));
        units
    }

    /// The contents of one unit as units of their own.
    pub fn expand(&self, path: &Path) -> Vec<Unit> {
        let mut units = Vec::new();
        self.descend(path, &mut units);
        units.sort_by(|a, b| a.path.cmp(&b.path));
        units
    }

    fn descend(&self, dir: &Path, units: &mut Vec<Unit>) {
        for entry in fs::read_dir(under(self.root, dir)).into_iter().flatten().flatten() {
            let path = dir.join(entry.file_name());
            if self.is_safe(&path) {
                continue;
            }
            let real = under(self.root, &path);
            // A link holds no data of its own and can't be kept. Systems have many of
            // them for compatibility, like /var/run.
            if stat(&real).is_some_and(|m| m.is_symlink()) {
                continue;
            }
            let is_dir = files::is_real_dir(&real);
            if is_dir && (is_container(&path) || self.rules.splits(&path)) {
                self.descend(&path, units);
                continue;
            }
            let extent = Extent::of(&real, &|child| self.is_safe(&self.logical(child)));
            if extent.files > 0 {
                units.push(Unit { path, is_dir, extent });
            }
        }
    }

    fn logical(&self, real: &Path) -> PathBuf {
        Path::new("/").join(real.strip_prefix(self.root).unwrap_or(real))
    }

    fn is_safe(&self, path: &Path) -> bool {
        let real = under(self.root, path);
        self.mounts.contains(&real) || self.rules.is_ignored(path) || self.rules.kept_by(path).is_some()
    }
}

fn is_container(path: &Path) -> bool {
    if CONTAINERS.iter().any(|c| path == Path::new(c)) {
        return true;
    }
    let inside_home = match path.strip_prefix("/home") {
        Ok(rest) => {
            let mut parts = rest.components();
            parts.next();
            parts.as_path()
        }
        Err(_) => match path.strip_prefix("/root") {
            Ok(rest) => rest,
            Err(_) => return false,
        },
    };
    inside_home.as_os_str().is_empty() || HOME_CONTAINERS.iter().any(|c| inside_home == Path::new(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::testing::Scratch;

    #[test]
    fn groups_drift_by_application_and_respects_rules() {
        let t = Scratch::new();
        for f in [
            "var/lib/app/a/1",
            "var/lib/app/b/2",
            "var/lib/mixed/kept/x",
            "var/lib/mixed/loose",
            "home/me/.config/tool/rc",
            "home/me/.cache/junk",
            "home/me/notes",
            "etc/hosts.bak",
        ] {
            t.write(f, "data");
        }
        fs::create_dir_all(t.0.join("var/lib/empty")).unwrap();
        std::os::unix::fs::symlink("../run", t.0.join("var/run")).unwrap();
        t.write("lists/ignore", "/home/*/.cache\n/lists\n");
        t.write("lists/keep", "/var/lib/mixed/kept/\n");

        let at = crate::Layout { declared: t.0.join("lists"), keep: t.0.join("none"), ..Default::default() };
        let rules = Rules::load(&at).unwrap();
        let scanner = Scanner { root: &t.0, rules: &rules, mounts: HashSet::new() };
        let mut got: Vec<_> = scanner.scan().iter().map(|u| u.path.display().to_string()).collect();
        got.sort();
        assert_eq!(
            got,
            [
                "/etc/hosts.bak",
                "/home/me/.config/tool",
                "/home/me/notes",
                "/var/lib/app",
                "/var/lib/mixed/loose"
            ]
        );
        assert_eq!(scanner.expand(Path::new("/var/lib/app")).len(), 2);
    }
}
