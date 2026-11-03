//! 4-Layer Configuration Hierarchy (`Flag > STRATA_* Env > $XDG_CONFIG_HOME/strata/config.yaml > Default`).

use crate::json::JsonValue;
use crate::term::{ColorMode, Printer};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Default,
    File,
    Env,
    Flag,
}

impl Origin {
    pub fn as_str(&self) -> &'static str {
        match self {
            Origin::Default => "default",
            Origin::File => "file",
            Origin::Env => "env",
            Origin::Flag => "flag",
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
pub struct CliConfig {
    pub flake_dir: Tracked<PathBuf>,
    pub manifest_path: Tracked<PathBuf>,
    pub persist_root: Tracked<PathBuf>,
    pub lock_file: Tracked<PathBuf>,
    pub color: Tracked<ColorMode>,
    pub verbose: Tracked<bool>,
    pub quiet: Tracked<bool>,
    pub json: Tracked<bool>,
    pub dry_run: Tracked<bool>,
    pub yes: Tracked<bool>,
    pub config_file: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct FlagOverrides {
    pub flake_dir: Option<PathBuf>,
    pub manifest_path: Option<PathBuf>,
    pub persist_root: Option<PathBuf>,
    pub lock_file: Option<PathBuf>,
    pub color: Option<ColorMode>,
    pub verbose: Option<bool>,
    pub quiet: Option<bool>,
    pub json: Option<bool>,
    pub dry_run: Option<bool>,
    pub yes: Option<bool>,
    pub config_file: Option<PathBuf>,
}

impl CliConfig {
    pub fn resolve(flags: &FlagOverrides) -> Result<Self, String> {
        let env_map: BTreeMap<String, String> = env::vars().collect();
        Self::resolve_with_env(flags, &env_map)
    }

    pub fn resolve_with_env(
        flags: &FlagOverrides,
        env_map: &BTreeMap<String, String>,
    ) -> Result<Self, String> {
        let default_flake = if Path::new("/persist/etc/nixos").exists() {
            PathBuf::from("/persist/etc/nixos")
        } else {
            PathBuf::from("/etc/nixos")
        };

        let mut cfg = Self {
            flake_dir: Tracked::default_val(default_flake.clone()),
            manifest_path: Tracked::default_val(default_flake.join("manifest.json")),
            persist_root: Tracked::default_val(PathBuf::from("/persist")),
            lock_file: Tracked::default_val(PathBuf::from("/run/lock/strata.lock")),
            color: Tracked::default_val(ColorMode::Auto),
            verbose: Tracked::default_val(false),
            quiet: Tracked::default_val(false),
            json: Tracked::default_val(false),
            dry_run: Tracked::default_val(false),
            yes: Tracked::default_val(false),
            config_file: None,
        };

        // Layer 2: Config file ($XDG_CONFIG_HOME/strata/config.yaml or STRATA_CONFIG_FILE or --config)
        let cfg_path = if let Some(p) = &flags.config_file {
            Some(p.clone())
        } else if let Some(p) = env_map.get("STRATA_CONFIG_FILE").filter(|s| !s.is_empty()) {
            Some(PathBuf::from(p))
        } else if let Some(xdg) = env_map.get("XDG_CONFIG_HOME").filter(|s| !s.is_empty()) {
            let candidate = PathBuf::from(xdg).join("strata/config.yaml");
            if candidate.exists() {
                Some(candidate)
            } else {
                None
            }
        } else if let Some(home) = env_map.get("HOME").filter(|s| !s.is_empty()) {
            let candidate = PathBuf::from(home).join(".config/strata/config.yaml");
            if candidate.exists() {
                Some(candidate)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(path) = cfg_path {
            if path.exists() {
                let raw = fs::read_to_string(&path)
                    .map_err(|e| format!("failed to read config file {}: {}", path.display(), e))?;
                let kv = parse_simple_yaml(&raw)?;
                cfg.config_file = Some(path);
                if let Some(v) = kv.get("flake_dir").or_else(|| kv.get("flakeDir")) {
                    let pb = PathBuf::from(v);
                    cfg.flake_dir.set(pb.clone(), Origin::File);
                    if cfg.manifest_path.origin == Origin::Default {
                        cfg.manifest_path.set(pb.join("manifest.json"), Origin::File);
                    }
                }
                if let Some(v) = kv.get("manifest_path").or_else(|| kv.get("manifestPath")) {
                    cfg.manifest_path.set(PathBuf::from(v), Origin::File);
                }
                if let Some(v) = kv.get("persist_root").or_else(|| kv.get("persistRoot")) {
                    cfg.persist_root.set(PathBuf::from(v), Origin::File);
                }
                if let Some(v) = kv.get("lock_file").or_else(|| kv.get("lockFile")) {
                    cfg.lock_file.set(PathBuf::from(v), Origin::File);
                }
                if let Some(v) = kv.get("color") {
                    if let Some(cm) = ColorMode::parse(v) {
                        cfg.color.set(cm, Origin::File);
                    }
                }
                if let Some(v) = kv.get("verbose").and_then(|s| parse_bool(s)) {
                    cfg.verbose.set(v, Origin::File);
                }
                if let Some(v) = kv.get("quiet").and_then(|s| parse_bool(s)) {
                    cfg.quiet.set(v, Origin::File);
                }
                if let Some(v) = kv.get("json").and_then(|s| parse_bool(s)) {
                    cfg.json.set(v, Origin::File);
                }
                if let Some(v) = kv.get("dry_run").or_else(|| kv.get("dryRun")).and_then(|s| parse_bool(s)) {
                    cfg.dry_run.set(v, Origin::File);
                }
                if let Some(v) = kv.get("yes").and_then(|s| parse_bool(s)) {
                    cfg.yes.set(v, Origin::File);
                }
            }
        }

        // Layer 3: Environment variables (STRATA_* and NO_COLOR)
        if let Some(v) = env_map.get("STRATA_FLAKE_DIR").filter(|s| !s.is_empty()) {
            let pb = PathBuf::from(v);
            cfg.flake_dir.set(pb.clone(), Origin::Env);
            if cfg.manifest_path.origin != Origin::File {
                cfg.manifest_path.set(pb.join("manifest.json"), Origin::Env);
            }
        }
        if let Some(v) = env_map.get("STRATA_MANIFEST").filter(|s| !s.is_empty()) {
            cfg.manifest_path.set(PathBuf::from(v), Origin::Env);
        }
        if let Some(v) = env_map.get("STRATA_PERSIST_ROOT").filter(|s| !s.is_empty()) {
            cfg.persist_root.set(PathBuf::from(v), Origin::Env);
        }
        if let Some(v) = env_map.get("STRATA_LOCK_FILE").filter(|s| !s.is_empty()) {
            cfg.lock_file.set(PathBuf::from(v), Origin::Env);
        }
        if let Some(v) = env_map.get("NO_COLOR").filter(|s| !s.is_empty()) {
            let _ = v;
            cfg.color.set(ColorMode::Never, Origin::Env);
        }
        if let Some(v) = env_map.get("STRATA_COLOR").filter(|s| !s.is_empty()) {
            if let Some(cm) = ColorMode::parse(v) {
                cfg.color.set(cm, Origin::Env);
            }
        }
        if let Some(v) = env_map.get("STRATA_VERBOSE").and_then(|s| parse_bool(s)) {
            cfg.verbose.set(v, Origin::Env);
        }
        if let Some(v) = env_map.get("STRATA_QUIET").and_then(|s| parse_bool(s)) {
            cfg.quiet.set(v, Origin::Env);
        }
        if let Some(v) = env_map.get("STRATA_JSON").and_then(|s| parse_bool(s)) {
            cfg.json.set(v, Origin::Env);
        }
        if let Some(v) = env_map.get("STRATA_DRY_RUN").and_then(|s| parse_bool(s)) {
            cfg.dry_run.set(v, Origin::Env);
        }
        if let Some(v) = env_map.get("STRATA_YES").and_then(|s| parse_bool(s)) {
            cfg.yes.set(v, Origin::Env);
        }

        // Layer 4: Explicit CLI Flags
        if let Some(v) = &flags.flake_dir {
            cfg.flake_dir.set(v.clone(), Origin::Flag);
            if flags.manifest_path.is_none() && cfg.manifest_path.origin != Origin::Env {
                cfg.manifest_path.set(v.join("manifest.json"), Origin::Flag);
            }
        }
        if let Some(v) = &flags.manifest_path {
            cfg.manifest_path.set(v.clone(), Origin::Flag);
        }
        if let Some(v) = &flags.persist_root {
            cfg.persist_root.set(v.clone(), Origin::Flag);
        }
        if let Some(v) = &flags.lock_file {
            cfg.lock_file.set(v.clone(), Origin::Flag);
        }
        if let Some(v) = flags.color {
            cfg.color.set(v, Origin::Flag);
        }
        if let Some(v) = flags.verbose {
            cfg.verbose.set(v, Origin::Flag);
        }
        if let Some(v) = flags.quiet {
            cfg.quiet.set(v, Origin::Flag);
        }
        if let Some(v) = flags.json {
            cfg.json.set(v, Origin::Flag);
        }
        if let Some(v) = flags.dry_run {
            cfg.dry_run.set(v, Origin::Flag);
        }
        if let Some(v) = flags.yes {
            cfg.yes.set(v, Origin::Flag);
        }

        Ok(cfg)
    }

    pub fn printer(&self) -> Printer {
        Printer::new(
            self.color.value,
            self.quiet.value,
            self.verbose.value,
            self.json.value,
        )
    }

    pub fn to_json(&self, show_origin: bool) -> JsonValue {
        let color_str = match self.color.value {
            ColorMode::Auto => "auto",
            ColorMode::Always => "always",
            ColorMode::Never => "never",
        };
        let wrap_str = |val: &str, origin: Origin| -> JsonValue {
            if show_origin {
                JsonValue::Object(vec![
                    ("value".into(), JsonValue::String(val.to_string())),
                    ("origin".into(), JsonValue::String(origin.as_str().to_string())),
                ])
            } else {
                JsonValue::String(val.to_string())
            }
        };
        let wrap_bool = |val: bool, origin: Origin| -> JsonValue {
            if show_origin {
                JsonValue::Object(vec![
                    ("value".into(), JsonValue::Bool(val)),
                    ("origin".into(), JsonValue::String(origin.as_str().to_string())),
                ])
            } else {
                JsonValue::Bool(val)
            }
        };

        JsonValue::Object(vec![
            (
                "flake_dir".into(),
                wrap_str(&self.flake_dir.value.display().to_string(), self.flake_dir.origin),
            ),
            (
                "manifest_path".into(),
                wrap_str(
                    &self.manifest_path.value.display().to_string(),
                    self.manifest_path.origin,
                ),
            ),
            (
                "persist_root".into(),
                wrap_str(
                    &self.persist_root.value.display().to_string(),
                    self.persist_root.origin,
                ),
            ),
            (
                "lock_file".into(),
                wrap_str(&self.lock_file.value.display().to_string(), self.lock_file.origin),
            ),
            ("color".into(), wrap_str(color_str, self.color.origin)),
            ("verbose".into(), wrap_bool(self.verbose.value, self.verbose.origin)),
            ("quiet".into(), wrap_bool(self.quiet.value, self.quiet.origin)),
            ("json".into(), wrap_bool(self.json.value, self.json.origin)),
            ("dry_run".into(), wrap_bool(self.dry_run.value, self.dry_run.origin)),
            ("yes".into(), wrap_bool(self.yes.value, self.yes.origin)),
        ])
    }

    pub fn print_show(&self, show_origin: bool) {
        if self.json.value {
            println!("{}", self.to_json(show_origin).to_string_pretty());
            return;
        }
        let p = self.printer();
        p.header("StrataOS Effective CLI Configuration");
        let rows: Vec<(&str, String, Origin)> = vec![
            (
                "flake_dir",
                self.flake_dir.value.display().to_string(),
                self.flake_dir.origin,
            ),
            (
                "manifest_path",
                self.manifest_path.value.display().to_string(),
                self.manifest_path.origin,
            ),
            (
                "persist_root",
                self.persist_root.value.display().to_string(),
                self.persist_root.origin,
            ),
            (
                "lock_file",
                self.lock_file.value.display().to_string(),
                self.lock_file.origin,
            ),
            (
                "color",
                match self.color.value {
                    ColorMode::Auto => "auto",
                    ColorMode::Always => "always",
                    ColorMode::Never => "never",
                }
                .to_string(),
                self.color.origin,
            ),
            ("verbose", self.verbose.value.to_string(), self.verbose.origin),
            ("quiet", self.quiet.value.to_string(), self.quiet.origin),
            ("json", self.json.value.to_string(), self.json.origin),
            ("dry_run", self.dry_run.value.to_string(), self.dry_run.origin),
            ("yes", self.yes.value.to_string(), self.yes.origin),
        ];

        for (key, val, orig) in rows {
            if show_origin {
                println!(
                    "  {:<15} = {:<34} {}",
                    p.bold(key),
                    val,
                    p.dim(&format!("({})", orig.as_str()))
                );
            } else {
                println!("  {:<15} = {}", p.bold(key), val);
            }
        }
    }
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

pub fn parse_simple_yaml(raw: &str) -> Result<BTreeMap<String, String>, String> {
    let mut map = BTreeMap::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" {
            continue;
        }
        let (k, v_part) = trimmed
            .split_once(':')
            .ok_or_else(|| format!("invalid config.yaml syntax on line {}", idx + 1))?;
        let key = k.trim().to_string();
        let mut val = v_part.trim();
        if !(val.starts_with('"') || val.starts_with('\'')) {
            if let Some((before_comment, _)) = val.split_once(" #") {
                val = before_comment.trim();
            }
        }
        let unquoted = if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
            || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        {
            &val[1..val.len() - 1]
        } else {
            val
        };
        map.insert(key, unquoted.to_string());
    }
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_precedence_flag_over_env_over_file() {
        let tmp = std::env::temp_dir().join("strata-test-config.yaml");
        fs::write(
            &tmp,
            "flake_dir: /from/file\nverbose: true\ncolor: always\n",
        )
        .unwrap();

        let mut env_map = BTreeMap::new();
        env_map.insert("STRATA_CONFIG_FILE".into(), tmp.display().to_string());
        env_map.insert("STRATA_FLAKE_DIR".into(), "/from/env".into());

        let mut flags = FlagOverrides::default();
        flags.color = Some(ColorMode::Never);

        let resolved = CliConfig::resolve_with_env(&flags, &env_map).unwrap();
        assert_eq!(resolved.flake_dir.value, PathBuf::from("/from/env"));
        assert_eq!(resolved.flake_dir.origin, Origin::Env);
        assert!(resolved.verbose.value);
        assert_eq!(resolved.verbose.origin, Origin::File);
        assert_eq!(resolved.color.value, ColorMode::Never);
        assert_eq!(resolved.color.origin, Origin::Flag);

        let _ = fs::remove_file(&tmp);
    }
}
