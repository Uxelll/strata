//! Lightweight, zero-subprocess `devenv` project scanner & generator.
//!
//! Scans one level inside `~/Projects`, detects languages from standard marker
//! files, and generates minimal, human-readable `devenv.nix` + `.envrc` files
//! without overwriting existing configuration unless explicitly requested.

use std::fs;
use std::path::{Path, PathBuf};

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

/// Writes `devenv.nix` (and `.envrc` if missing) inside `dir`.
/// Refuses symlinked directories/targets and never overwrites `devenv.nix` unless `overwrite == true`.
pub fn write_devenv_files(dir: &Path, stack: &DevStack, overwrite: bool) -> Result<String, String> {
    let dir_meta = fs::symlink_metadata(dir)
        .map_err(|e| format!("Cannot access '{}': {}", dir.display(), e))?;
    if !dir_meta.file_type().is_dir() || dir_meta.file_type().is_symlink() {
        return Err(format!(
            "Refusing to write into non-directory or symlink '{}'.",
            dir.display()
        ));
    }

    let devenv_path = dir.join("devenv.nix");
    if let Ok(meta) = fs::symlink_metadata(&devenv_path) {
        if meta.file_type().is_symlink() {
            return Err(format!(
                "Refusing to overwrite symlink '{}'.",
                devenv_path.display()
            ));
        }
        if !overwrite {
            return Err(format!(
                "'{}' already exists — leaving it untouched.",
                devenv_path.display()
            ));
        }
    }

    let content = render_devenv_nix(stack);
    fs::write(&devenv_path, content)
        .map_err(|e| format!("Failed to write '{}': {}", devenv_path.display(), e))?;

    let envrc_path = dir.join(".envrc");
    let wrote_envrc = if fs::symlink_metadata(&envrc_path).is_err() {
        fs::write(&envrc_path, "use devenv\n")
            .map_err(|e| format!("Failed to write '{}': {}", envrc_path.display(), e))?;
        true
    } else {
        false
    };

    if wrote_envrc {
        Ok(format!(
            "Created devenv.nix and .envrc in {}.",
            dir.display()
        ))
    } else {
        Ok(format!(
            "Created devenv.nix in {} (kept existing .envrc).",
            dir.display()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(fs::read_to_string(dir.join(".envrc")).unwrap(), "# custom\n");

        // Refuses overwrite when overwrite == false
        assert!(write_devenv_files(&dir, &stack, false).is_err());

        // Refuses symlinked directory
        let link =
            std::env::temp_dir().join(format!("strata-devenv-link-{}", std::process::id()));
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(write_devenv_files(&link, &stack, true).is_err());

        let _ = fs::remove_file(&link);
        let _ = fs::remove_dir_all(&dir);
    }
}
