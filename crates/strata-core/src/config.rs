//! Application Runtime Configuration Resolver (`Override > STRATA_* Env > Auto-Discovered Default`).

use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Default,
    Env,
    Override,
}

impl Origin {
    pub fn as_str(&self) -> &'static str {
        match self {
            Origin::Default => "default",
            Origin::Env => "env",
            Origin::Override => "override",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Tracked<T> {
    pub value: T,
    pub origin: Origin,
}

impl<T> Tracked<T> {
    pub fn default_val(value: T) -> Self {
        Self {
            value,
            origin: Origin::Default,
        }
    }

    pub fn set(&mut self, value: T, origin: Origin) {
        self.value = value;
        self.origin = origin;
    }
}

#[derive(Clone, Debug)]
pub struct ConfigEntry {
    pub key: &'static str,
    pub env_var: &'static str,
    pub value: String,
    pub origin: Origin,
    pub description: &'static str,
}

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub flake_dir: Tracked<PathBuf>,
    pub manifest_path: Tracked<PathBuf>,
    pub persist_root: Tracked<PathBuf>,
    pub lock_file: Tracked<PathBuf>,
    pub verbose: Tracked<bool>,
    pub dry_run: Tracked<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct ConfigOverrides {
    pub flake_dir: Option<PathBuf>,
    pub manifest_path: Option<PathBuf>,
    pub persist_root: Option<PathBuf>,
    pub lock_file: Option<PathBuf>,
    pub verbose: Option<bool>,
    pub dry_run: Option<bool>,
}

impl AppConfig {
    pub fn resolve(overrides: &ConfigOverrides) -> Result<Self, String> {
        let env_map: BTreeMap<String, String> = env::vars().collect();
        Self::resolve_with_env(overrides, &env_map)
    }

    pub fn discover_default_flake_dir() -> PathBuf {
        if Path::new("/persist/etc/nixos").exists() {
            return PathBuf::from("/persist/etc/nixos");
        }
        if Path::new("/etc/strata/flake/flake.nix").exists() {
            return PathBuf::from("/etc/strata/flake");
        }
        if Path::new("/etc/nixos/flake.nix").exists()
            && Path::new("/etc/nixos/modules/stateless.nix").exists()
        {
            return PathBuf::from("/etc/nixos");
        }
        if let Ok(cwd) = env::current_dir() {
            let mut cur: Option<&Path> = Some(cwd.as_path());
            while let Some(dir) = cur {
                if dir.join("flake.nix").exists() && dir.join("modules/stateless.nix").exists() {
                    return dir.to_path_buf();
                }
                cur = dir.parent();
            }
        }
        if let Ok(exe) = env::current_exe() {
            let mut cur: Option<&Path> = exe.parent();
            while let Some(dir) = cur {
                if dir.join("flake.nix").exists() && dir.join("modules/stateless.nix").exists() {
                    return dir.to_path_buf();
                }
                cur = dir.parent();
            }
        }
        PathBuf::from("/etc/nixos")
    }

    pub fn resolve_with_env(
        overrides: &ConfigOverrides,
        env_map: &BTreeMap<String, String>,
    ) -> Result<Self, String> {
        let default_flake = Self::discover_default_flake_dir();

        let mut cfg = Self {
            flake_dir: Tracked::default_val(default_flake.clone()),
            manifest_path: Tracked::default_val(default_flake.join("manifest.json")),
            persist_root: Tracked::default_val(PathBuf::from("/persist")),
            lock_file: Tracked::default_val(PathBuf::from("/run/lock/strata.lock")),
            verbose: Tracked::default_val(false),
            dry_run: Tracked::default_val(false),
        };

        let mut manifest_explicit = false;
        if let Some(v) = env_map.get("STRATA_FLAKE_DIR").filter(|s| !s.is_empty()) {
            let pb = PathBuf::from(v);
            cfg.flake_dir.set(pb.clone(), Origin::Env);
            cfg.manifest_path.set(pb.join("manifest.json"), Origin::Env);
        }
        if let Some(v) = env_map.get("STRATA_MANIFEST").filter(|s| !s.is_empty()) {
            cfg.manifest_path.set(PathBuf::from(v), Origin::Env);
            manifest_explicit = true;
        }
        if let Some(v) = env_map.get("STRATA_PERSIST_ROOT").filter(|s| !s.is_empty()) {
            cfg.persist_root.set(PathBuf::from(v), Origin::Env);
        }
        if let Some(v) = env_map.get("STRATA_LOCK_FILE").filter(|s| !s.is_empty()) {
            cfg.lock_file.set(PathBuf::from(v), Origin::Env);
        }
        if let Some(v) = env_map.get("STRATA_VERBOSE").and_then(|s| parse_bool(s)) {
            cfg.verbose.set(v, Origin::Env);
        }
        if let Some(v) = env_map.get("STRATA_DRY_RUN").and_then(|s| parse_bool(s)) {
            cfg.dry_run.set(v, Origin::Env);
        }

        if let Some(v) = &overrides.flake_dir {
            cfg.flake_dir.set(v.clone(), Origin::Override);
            if overrides.manifest_path.is_none() && !manifest_explicit {
                cfg.manifest_path
                    .set(v.join("manifest.json"), Origin::Override);
            }
        }
        if let Some(v) = &overrides.manifest_path {
            cfg.manifest_path.set(v.clone(), Origin::Override);
        }
        if let Some(v) = &overrides.persist_root {
            cfg.persist_root.set(v.clone(), Origin::Override);
        }
        if let Some(v) = &overrides.lock_file {
            cfg.lock_file.set(v.clone(), Origin::Override);
        }
        if let Some(v) = overrides.verbose {
            cfg.verbose.set(v, Origin::Override);
        }
        if let Some(v) = overrides.dry_run {
            cfg.dry_run.set(v, Origin::Override);
        }

        Ok(cfg)
    }

    pub fn entries(&self) -> Vec<ConfigEntry> {
        vec![
            ConfigEntry {
                key: "flake_dir",
                env_var: "STRATA_FLAKE_DIR",
                value: self.flake_dir.value.display().to_string(),
                origin: self.flake_dir.origin,
                description: "Path to the StrataOS NixOS flake directory.",
            },
            ConfigEntry {
                key: "manifest_path",
                env_var: "STRATA_MANIFEST",
                value: self.manifest_path.value.display().to_string(),
                origin: self.manifest_path.origin,
                description: "Path to the Schema v2 declarative manifest.json file.",
            },
            ConfigEntry {
                key: "persist_root",
                env_var: "STRATA_PERSIST_ROOT",
                value: self.persist_root.value.display().to_string(),
                origin: self.persist_root.origin,
                description: "Root directory for persistent Btrfs state and secrets.",
            },
            ConfigEntry {
                key: "lock_file",
                env_var: "STRATA_LOCK_FILE",
                value: self.lock_file.value.display().to_string(),
                origin: self.lock_file.origin,
                description: "Advisory flock lock file serializing transactional mutations.",
            },
            ConfigEntry {
                key: "verbose",
                env_var: "STRATA_VERBOSE",
                value: self.verbose.value.to_string(),
                origin: self.verbose.origin,
                description: "Capture full build and system diagnostic output logs.",
            },
            ConfigEntry {
                key: "dry_run",
                env_var: "STRATA_DRY_RUN",
                value: self.dry_run.value.to_string(),
                origin: self.dry_run.origin,
                description: "Simulation mode: validate and preview changes without writing state.",
            },
        ]
    }
}

pub fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_precedence_override_over_env_over_default() {
        let mut env_map = BTreeMap::new();
        env_map.insert("STRATA_FLAKE_DIR".into(), "/from/env".into());
        env_map.insert("STRATA_VERBOSE".into(), "true".into());

        let overrides = ConfigOverrides {
            dry_run: Some(true),
            ..Default::default()
        };

        let resolved = AppConfig::resolve_with_env(&overrides, &env_map).unwrap();
        assert_eq!(resolved.flake_dir.value, PathBuf::from("/from/env"));
        assert_eq!(resolved.flake_dir.origin, Origin::Env);
        assert_eq!(
            resolved.manifest_path.value,
            PathBuf::from("/from/env/manifest.json")
        );
        assert!(resolved.verbose.value);
        assert_eq!(resolved.verbose.origin, Origin::Env);
        assert!(resolved.dry_run.value);
        assert_eq!(resolved.dry_run.origin, Origin::Override);
    }
}
