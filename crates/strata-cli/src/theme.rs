//! StrataOS Multi-Toolkit Runtime Theme Engine (`strata-theme` / `strata theme`).
//! Synchronizes WCAG-verified palettes across KDE Plasma 6, GTK 3/4, Kitty, btop, and Neovim.

use crate::config::CliConfig;
use crate::json::JsonValue;
use crate::schema::PALETTES;
use crate::state::{load_manifest, save_manifest_atomic};
use crate::{EXIT_OK, EXIT_USAGE};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub struct ThemeMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub mode: &'static str,
    pub family: &'static str,
    pub bg0: &'static str,
    pub fg0: &'static str,
    pub primary: &'static str,
    pub description: &'static str,
}

pub const THEME_CATALOGUE: &[ThemeMeta] = &[
    ThemeMeta {
        id: "obsidian-cyan",
        name: "Obsidian Cyan",
        mode: "dark",
        family: "Architectural Slate & Electric Cyan",
        bg0: "#0b0e14",
        fg0: "#edf2f7",
        primary: "#47d4e8",
        description: "Flagship high-contrast obsidian slate paired with precision electric cyan.",
    },
    ThemeMeta {
        id: "nordic-aurora",
        name: "Nordic Aurora",
        mode: "dark",
        family: "Polar Slate & Boreal Teal",
        bg0: "#10141c",
        fg0: "#eef3f8",
        primary: "#38d9c0",
        description: "Calm polar slate engineered for extended software engineering sessions.",
    },
    ThemeMeta {
        id: "carbon-violet",
        name: "Carbon Violet",
        mode: "dark",
        family: "Deep Carbon & Luminous Iris",
        bg0: "#0d1118",
        fg0: "#edf2f7",
        primary: "#a390f8",
        description: "Studio-grade neutral carbon canvas with luminous iris and cobalt accents.",
    },
    ThemeMeta {
        id: "evergreen-mist",
        name: "Evergreen Mist",
        mode: "dark",
        family: "Basalt Slate & Alpine Jade",
        bg0: "#0b0e14",
        fg0: "#eef3f8",
        primary: "#3ed68e",
        description: "Organic basalt slate with crisp alpine jade and mint accents.",
    },
    ThemeMeta {
        id: "titanium-amber",
        name: "Titanium Amber",
        mode: "dark",
        family: "Industrial Titanium & Precision Amber",
        bg0: "#10141c",
        fg0: "#edf2f7",
        primary: "#f2ae38",
        description: "Instrumentation-inspired titanium dark theme with high-visibility amber.",
    },
    ThemeMeta {
        id: "alabaster-ink",
        name: "Alabaster Ink",
        mode: "light",
        family: "Pure Alabaster & Deep Cobalt Ink",
        bg0: "#f8fafc",
        fg0: "#0b0e14",
        primary: "#1e5bd6",
        description: "True daylight paper-white theme with deep cobalt ink for bright ambient light.",
    },
    ThemeMeta {
        id: "solar-parchment",
        name: "Solar Parchment",
        mode: "light",
        family: "Editorial Ivory & Ultramarine Ink",
        bg0: "#f4f6f9",
        fg0: "#10141c",
        primary: "#4a43d6",
        description: "Soft editorial daylight theme engineered for long-form reading and documentation.",
    },
];

pub fn current_theme_id(cfg: &CliConfig) -> String {
    if let Ok(home) = env::var("HOME") {
        let user_file = Path::new(&home).join(".config/strata/current-theme");
        if let Ok(s) = fs::read_to_string(&user_file) {
            let trimmed = s.trim();
            if PALETTES.contains(&trimmed) {
                return trimmed.to_string();
            }
        }
    }
    if let Ok(s) = fs::read_to_string("/etc/xdg/strata/current-theme") {
        let trimmed = s.trim();
        if PALETTES.contains(&trimmed) {
            return trimmed.to_string();
        }
    }
    if let Ok(doc) = load_manifest(&cfg.manifest_path.value) {
        if let Some(s) = doc.get_path(&["theme", "palette"]).and_then(|v| v.as_str()) {
            if PALETTES.contains(&s) {
                return s.to_string();
            }
        }
    }
    "obsidian-cyan".to_string()
}

pub fn cmd_theme(cfg: &CliConfig, args: &[String]) -> i32 {
    let p = cfg.printer();
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");

    match sub {
        "list" | "ls" => {
            let active = current_theme_id(cfg);
            if cfg.json.value {
                let items: Vec<JsonValue> = THEME_CATALOGUE
                    .iter()
                    .map(|t| {
                        JsonValue::Object(vec![
                            ("id".into(), JsonValue::String(t.id.into())),
                            ("name".into(), JsonValue::String(t.name.into())),
                            ("mode".into(), JsonValue::String(t.mode.into())),
                            ("family".into(), JsonValue::String(t.family.into())),
                            ("bg0".into(), JsonValue::String(t.bg0.into())),
                            ("fg0".into(), JsonValue::String(t.fg0.into())),
                            ("primary".into(), JsonValue::String(t.primary.into())),
                            ("description".into(), JsonValue::String(t.description.into())),
                            ("active".into(), JsonValue::Bool(t.id == active)),
                        ])
                    })
                    .collect();
                println!("{}", JsonValue::Array(items).to_string_pretty());
            } else {
                p.header("StrataOS WCAG 2.1 Verified Design Palettes (5 Dark + 2 Daylight)");
                for t in THEME_CATALOGUE {
                    let badge = if t.id == active {
                        p.green("* active")
                    } else {
                        String::new()
                    };
                    println!(
                        "  {:<18} [{:<5}] {:<20} {} {}",
                        p.bold(t.id),
                        t.mode,
                        t.name,
                        p.dim(t.description),
                        badge
                    );
                }
            }
            EXIT_OK
        }
        "current" => {
            let active = current_theme_id(cfg);
            let meta = THEME_CATALOGUE
                .iter()
                .find(|t| t.id == active)
                .unwrap_or(&THEME_CATALOGUE[0]);
            if cfg.json.value {
                let out = JsonValue::Object(vec![
                    ("id".into(), JsonValue::String(meta.id.into())),
                    ("name".into(), JsonValue::String(meta.name.into())),
                    ("mode".into(), JsonValue::String(meta.mode.into())),
                    ("bg0".into(), JsonValue::String(meta.bg0.into())),
                    ("fg0".into(), JsonValue::String(meta.fg0.into())),
                    ("primary".into(), JsonValue::String(meta.primary.into())),
                ]);
                println!("{}", out.to_string_pretty());
            } else {
                println!("{} ({}, mode={})", p.bold(meta.id), meta.name, meta.mode);
            }
            EXIT_OK
        }
        "preview" => {
            let target = args
                .get(1)
                .map(|s| s.as_str())
                .unwrap_or_else(|| "obsidian-cyan");
            let Some(meta) = THEME_CATALOGUE.iter().find(|t| t.id == target) else {
                p.error(&format!(
                    "unknown palette '{}'. Expected one of: {}",
                    target,
                    PALETTES.join(", ")
                ));
                return EXIT_USAGE;
            };
            p.header(&format!("Palette Preview: {} ({})", meta.name, meta.id));
            println!("  Mode:        {}", meta.mode);
            println!("  Family:      {}", meta.family);
            println!("  Background:  {}", meta.bg0);
            println!("  Foreground:  {}", meta.fg0);
            println!("  Primary:     {}", meta.primary);
            println!("  Description: {}", meta.description);
            EXIT_OK
        }
        "apply" | "set" => {
            let Some(target) = args.get(1).filter(|s| !s.starts_with('-')).map(|s| s.as_str()) else {
                p.error(&format!(
                    "usage: strata-theme apply <{}> [--persist]",
                    PALETTES.join("|")
                ));
                return EXIT_USAGE;
            };
            let Some(meta) = THEME_CATALOGUE.iter().find(|t| t.id == target) else {
                p.error(&format!(
                    "unknown palette '{}'. Expected one of: {}",
                    target,
                    PALETTES.join(", ")
                ));
                return EXIT_USAGE;
            };
            let persist_manifest = args.iter().any(|a| a == "--persist");

            if cfg.dry_run.value {
                p.info(&format!(
                    "[dry-run] Would apply theme '{}' ({}) across KDE, GTK, Kitty, btop, Neovim (persist={})",
                    meta.id, meta.mode, persist_manifest
                ));
                return EXIT_OK;
            }

            if let Ok(home) = env::var("HOME") {
                let hp = PathBuf::from(home);
                let strata_cfg = hp.join(".config/strata");
                let _ = fs::create_dir_all(&strata_cfg);
                let _ = fs::write(
                    strata_cfg.join("current-theme"),
                    format!("{}\n", meta.id),
                );

                // Copy compiled assets if present in /run/current-system/sw/share/strata/themes/<id>
                let sys_theme_dir =
                    PathBuf::from(format!("/run/current-system/sw/share/strata/themes/{}", meta.id));
                if sys_theme_dir.exists() {
                    copy_if_exists(
                        &sys_theme_dir.join("kde.colors"),
                        &hp.join(".config/kdeglobals"),
                    );
                    copy_if_exists(
                        &sys_theme_dir.join("gtk.css"),
                        &hp.join(".config/gtk-3.0/gtk.css"),
                    );
                    copy_if_exists(
                        &sys_theme_dir.join("gtk.css"),
                        &hp.join(".config/gtk-4.0/gtk.css"),
                    );
                    copy_if_exists(
                        &sys_theme_dir.join("kitty.conf"),
                        &hp.join(".config/kitty/current-theme.conf"),
                    );
                    copy_if_exists(
                        &sys_theme_dir.join("btop.theme"),
                        &hp.join(format!(".config/btop/themes/{}.theme", meta.id)),
                    );
                    copy_if_exists(
                        &sys_theme_dir.join("nvim.lua"),
                        &hp.join(".config/nvim/init.lua"),
                    );
                }

                // Live-notify KDE Plasma & Kitty if running
                let _ = Command::new("plasma-apply-colorscheme")
                    .arg(meta.id)
                    .output();
                let _ = Command::new("pkill")
                    .args(["-USR1", "-x", "kitty"])
                    .output();
            }

            if persist_manifest && cfg.manifest_path.value.exists() {
                if let Ok(mut doc) = load_manifest(&cfg.manifest_path.value) {
                    doc.set_path(&["theme", "palette"], JsonValue::String(meta.id.into()));
                    if let Err(rc) = save_manifest_atomic(cfg, &doc) {
                        return rc;
                    }
                }
            }

            if cfg.json.value {
                let out = JsonValue::Object(vec![
                    ("applied".into(), JsonValue::String(meta.id.into())),
                    ("mode".into(), JsonValue::String(meta.mode.into())),
                    ("persisted".into(), JsonValue::Bool(persist_manifest)),
                ]);
                println!("{}", out.to_string_pretty());
            } else {
                p.ok(&format!(
                    "Applied StrataOS palette '{}' ({})",
                    meta.name, meta.id
                ));
            }
            EXIT_OK
        }
        "--help" | "-h" | "help" => {
            print_theme_help();
            EXIT_OK
        }
        _ => {
            p.error(&format!(
                "unknown theme subcommand '{}'. Expected: list, current, preview, apply",
                sub
            ));
            EXIT_USAGE
        }
    }
}

fn copy_if_exists(src: &Path, dst: &Path) {
    if src.exists() {
        if let Some(parent) = dst.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::copy(src, dst);
    }
}

pub fn print_theme_help() {
    println!(
        "strata-theme — StrataOS Multi-Toolkit Runtime Theme Switcher

USAGE:
  strata-theme <SUBCOMMAND> [OPTIONS]

SUBCOMMANDS:
  list                   List all 7 WCAG-verified StrataOS palettes (5 Dark + 2 Daylight)
  current                Show the currently active palette
  preview <PALETTE>      Display color tokens and metadata for a palette
  apply <PALETTE>        Live-switch KDE, GTK 3/4, Kitty, btop, and Neovim to <PALETTE>

OPTIONS:
  --persist              Also persist the selected palette into manifest.json
  --json                 Emit structured JSON output
  --dry-run              Preview actions without modifying files
  --help, -h             Show this help message"
    );
}
