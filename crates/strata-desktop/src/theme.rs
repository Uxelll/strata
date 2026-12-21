//! StrataOS Multi-Toolkit Runtime Theme Engine & Minimalist Technical Workbench GPUI Design System.
//! Loads the audited dark and light palettes,
//! maps them into typed GPUI `DesignTokens`, and synchronizes palettes across KDE Plasma 6,
//! desktop GTK 3/4 configs, Kitty, btop, and Neovim.

use crate::config::AppConfig;
use crate::contract::palettes;
use crate::json::JsonValue;
use crate::state::{load_manifest, mutate_manifest};
use gpui::{hsla, rgb, rgba, Hsla};
use serde::Deserialize;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

const THEMES_JSON: &str = include_str!(env!("STRATA_THEMES_JSON"));

pub const SP_XS: f32 = 4.0;
pub const SP_SM: f32 = 8.0;
pub const SP_MD: f32 = 14.0;
pub const SP_LG: f32 = 20.0;
pub const SP_XL: f32 = 24.0;
pub const R_SM: f32 = 4.0;
pub const R_MD: f32 = 9.0;
pub const R_LG: f32 = 15.0;

#[derive(Clone, Debug, Deserialize)]
pub struct ThemeMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub mode: &'static str,
    #[serde(default)]
    pub family: &'static str,
    pub bg0: &'static str,
    pub fg0: &'static str,
    pub surface: &'static str,
    pub surface_alt: &'static str,
    pub muted: &'static str,
    pub primary: &'static str,
    pub swatches: [&'static str; 7],
    #[serde(default = "default_contrast")]
    pub contrast: &'static str,
    #[serde(default)]
    pub description: &'static str,
}

fn default_contrast() -> &'static str {
    "15.41:1"
}

/// Typed GPUI design tokens derived dynamically from any of the dual-polarity
/// WCAG 2.1 AA/AAA StrataOS palettes.
#[derive(Clone, Copy, Debug)]
pub struct DesignTokens {
    pub is_light: bool,
    // Adwaita-style semantic surfaces.
    pub window_bg: Hsla,
    pub view_bg: Hsla,
    pub sidebar_bg: Hsla,
    pub headerbar_bg: Hsla,
    pub card_bg: Hsla,
    pub card_alt_bg: Hsla,
    pub popover_bg: Hsla,
    pub dialog_bg: Hsla,
    pub fg_secondary: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    pub hover: Hsla,
    pub active: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_soft: Hsla,
    pub accent_softer: Hsla,
    pub accent_border: Hsla,
    pub accent_fg: Hsla,
    pub success: Hsla,
    pub success_soft: Hsla,
    pub warning: Hsla,
    pub warning_soft: Hsla,
    pub error: Hsla,
    pub error_soft: Hsla,
    // Compatibility aliases used by the existing presentation modules.
    pub bg: Hsla,
    pub surface: Hsla,
    pub surface_alt: Hsla,
    pub panel_bg: Hsla,
    pub inset_bg: Hsla,
    pub console_bg: Hsla,
    pub header_bg: Hsla,
    pub fg: Hsla,
    pub fg_muted: Hsla,
    pub fg_on_primary: Hsla,
    pub hairline: Hsla,
    pub hairline_strong: Hsla,
    pub focus_ring: Hsla,
    pub hover_wash: Hsla,
    pub active_wash: Hsla,
    pub primary: Hsla,
    pub primary_solid_hover: Hsla,
    pub primary_soft: Hsla,
    pub primary_hover: Hsla,
    pub primary_border: Hsla,
    pub ok_bg: Hsla,
    pub ok_fg: Hsla,
    pub ok_border: Hsla,
    pub warn_bg: Hsla,
    pub warn_fg: Hsla,
    pub warn_border: Hsla,
    pub err_bg: Hsla,
    pub err_hover: Hsla,
    pub err_fg: Hsla,
    pub err_border: Hsla,
    pub part_esp: Hsla,
    pub part_luks: Hsla,
    pub part_btrfs: Hsla,
}

static THEMES: OnceLock<Vec<ThemeMeta>> = OnceLock::new();

pub fn theme_catalogue() -> &'static [ThemeMeta] {
    THEMES
        .get_or_init(|| {
            serde_json::from_str::<Vec<ThemeMeta>>(THEMES_JSON).unwrap_or_else(|e| {
                eprintln!("fatal: embedded STRATA_THEMES_JSON is invalid: {e}");
                std::process::exit(1);
            })
        })
        .as_slice()
}

pub fn get_theme(id: &str) -> &'static ThemeMeta {
    let cat = theme_catalogue();
    cat.iter().find(|t| t.id == id).unwrap_or(&cat[0])
}

pub fn parse_hex_rgb_u32(hex: &str) -> u32 {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6 {
        if let Ok(v) = u32::from_str_radix(s, 16) {
            return v;
        }
    }
    0x151c28
}

pub fn hex_color(hex: &str) -> Hsla {
    rgb(parse_hex_rgb_u32(hex)).into()
}

pub fn hex_alpha(hex: &str, alpha: f32) -> Hsla {
    let v = parse_hex_rgb_u32(hex);
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    rgba((v << 8) | a).into()
}

pub fn hex_u32_alpha(hex: u32, alpha: f32) -> Hsla {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    rgba((hex << 8) | a).into()
}

fn relative_luminance(hex: &str) -> f32 {
    let v = parse_hex_rgb_u32(hex);
    let channel = |shift: u32| {
        let c = ((v >> shift) & 0xff) as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

fn contrast_ratio(a: f32, b: f32) -> f32 {
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

/// Computes the GPUI presentation palette from a StrataOS `ThemeMeta`.
/// GNOME-style neutral Adwaita surfaces are shared by every theme; the selected
/// palette supplies polarity and the accent color, while status colors stay
/// semantically accessible in both light and dark modes.
pub fn tokens_for_theme(meta: &ThemeMeta) -> DesignTokens {
    let is_light = meta.mode == "light";
    let c = |hex: u32| -> Hsla { rgb(hex).into() };
    let (window_bg, view_bg, sidebar_bg, headerbar_bg, card_bg, card_alt_bg, popover_bg, dialog_bg) =
        if is_light {
            (
                c(0xf5f5f4),
                c(0xffffff),
                c(0xeaeae8),
                c(0xfbfbfa),
                c(0xffffff),
                c(0xf0f0ee),
                c(0xffffff),
                c(0xfafafa),
            )
        } else {
            (
                c(0x222226),
                c(0x1b1b1e),
                c(0x2a2a2e),
                c(0x2e2e32),
                c(0x2c2c30),
                c(0x36363b),
                c(0x3a3a3f),
                c(0x2c2c30),
            )
        };
    let fg: Hsla = rgb(if is_light { 0x242426u32 } else { 0xffffffu32 }).into();
    let fg_secondary: Hsla = rgb(if is_light { 0x4a4a4fu32 } else { 0xc9c9cdu32 }).into();
    let fg_muted: Hsla = rgb(if is_light { 0x6b6b72u32 } else { 0xa6a6adu32 }).into();
    let border = if is_light {
        hsla(0.0, 0.0, 0.0, 0.10)
    } else {
        hsla(0.0, 0.0, 1.0, 0.105)
    };
    let border_strong = if is_light {
        hsla(0.0, 0.0, 0.0, 0.17)
    } else {
        hsla(0.0, 0.0, 1.0, 0.17)
    };
    let hover = if is_light {
        hsla(0.0, 0.0, 0.0, 0.05)
    } else {
        hsla(0.0, 0.0, 1.0, 0.065)
    };
    let active = if is_light {
        hsla(0.0, 0.0, 0.0, 0.085)
    } else {
        hsla(0.0, 0.0, 1.0, 0.11)
    };

    let accent = hex_color(meta.primary);
    let accent_hover = hsla(
        accent.h,
        accent.s,
        if is_light {
            (accent.l - 0.05).clamp(0.12, 0.88)
        } else {
            (accent.l + 0.07).clamp(0.2, 0.9)
        },
        1.0,
    );
    let accent_soft = hex_alpha(meta.primary, if is_light { 0.12 } else { 0.17 });
    let accent_softer = hex_alpha(meta.primary, if is_light { 0.06 } else { 0.08 });
    let accent_border = hex_alpha(meta.primary, 0.42);
    let accent_fg: Hsla = if contrast_ratio(relative_luminance(meta.primary), 1.0)
        >= contrast_ratio(relative_luminance(meta.primary), relative_luminance("#08181f"))
    {
        c(0xffffff)
    } else {
        c(0x08181f)
    };

    let (success_hex, warning_hex, error_hex) = if is_light {
        (0x1a8757u32, 0x9d6209u32, 0xbf3838u32)
    } else {
        (0x5cc99au32, 0xe8aa4eu32, 0xef7f7fu32)
    };
    let success: Hsla = rgb(success_hex).into();
    let warning: Hsla = rgb(warning_hex).into();
    let error: Hsla = rgb(error_hex).into();
    let success_soft = hex_u32_alpha(success_hex, if is_light { 0.11 } else { 0.15 });
    let warning_soft = hex_u32_alpha(warning_hex, if is_light { 0.12 } else { 0.15 });
    let error_soft = hex_u32_alpha(error_hex, if is_light { 0.11 } else { 0.15 });

    DesignTokens {
        is_light,
        window_bg,
        view_bg,
        sidebar_bg,
        headerbar_bg,
        card_bg,
        card_alt_bg,
        popover_bg,
        dialog_bg,
        fg,
        fg_secondary,
        fg_muted,
        border,
        border_strong,
        hover,
        active,
        accent,
        accent_hover,
        accent_soft,
        accent_softer,
        accent_border,
        accent_fg,
        success,
        success_soft,
        warning,
        warning_soft,
        error,
        error_soft,
        // Compatibility aliases.
        bg: window_bg,
        surface: card_bg,
        surface_alt: card_alt_bg,
        panel_bg: card_bg,
        inset_bg: card_alt_bg,
        console_bg: view_bg,
        header_bg: headerbar_bg,
        fg_on_primary: accent_fg,
        hairline: border,
        hairline_strong: border_strong,
        focus_ring: accent,
        hover_wash: hover,
        active_wash: active,
        primary: accent,
        primary_solid_hover: accent_hover,
        primary_soft: accent_soft,
        primary_hover: accent_soft,
        primary_border: accent_border,
        ok_bg: success_soft,
        ok_fg: success,
        ok_border: hex_u32_alpha(success_hex, 0.32),
        warn_bg: warning_soft,
        warn_fg: warning,
        warn_border: hex_u32_alpha(warning_hex, 0.32),
        err_bg: error_soft,
        err_hover: hex_u32_alpha(error_hex, 0.24),
        err_fg: error,
        err_border: hex_u32_alpha(error_hex, 0.34),
        part_esp: rgb(0x38bdf8u32).into(),
        part_luks: rgb(0xf59e0bu32).into(),
        part_btrfs: rgb(0x10b981u32).into(),
    }
}

pub fn current_theme_id(cfg: &AppConfig) -> String {
    let valid = palettes();
    if let Ok(home) = env::var("HOME") {
        let user_file = Path::new(&home).join(".config/strata/current-theme");
        if let Ok(s) = fs::read_to_string(&user_file) {
            let trimmed = s.trim();
            if valid.contains(&trimmed) {
                return trimmed.to_string();
            }
        }
    }
    if let Ok(s) = fs::read_to_string("/etc/xdg/strata/current-theme") {
        let trimmed = s.trim();
        if valid.contains(&trimmed) {
            return trimmed.to_string();
        }
    }
    if let Ok(doc) = load_manifest(&cfg.manifest_path.value) {
        if let Some(s) = doc.get_path(&["theme", "palette"]).and_then(|v| v.as_str()) {
            if valid.contains(&s) {
                return s.to_string();
            }
        }
        if doc.get("edition").and_then(|v| v.as_str()) == Some("origin") {
            return "origin-stone".to_string();
        }
    }
    if fs::read_to_string("/etc/strata/edition")
        .map(|s| s.trim() == "origin")
        .unwrap_or(false)
        || env::var("STRATA_EDITION").as_deref() == Ok("origin")
    {
        return "origin-stone".to_string();
    }
    "origin-stone".to_string()
}

pub fn apply_theme(
    cfg: &AppConfig,
    target_id: &str,
    persist_manifest: bool,
) -> Result<String, String> {
    let Some(meta) = theme_catalogue().iter().find(|t| t.id == target_id) else {
        return Err(format!(
            "unknown palette '{}'. Expected one of: {}",
            target_id,
            palettes().join(", ")
        ));
    };

    if cfg.dry_run.value {
        return Ok(format!(
            "[Simulation Mode] Would apply palette '{}' ({}) across KDE, GTK, Kitty, btop, and Neovim (persist={})",
            meta.id, meta.mode, persist_manifest
        ));
    }

    if let Ok(home) = env::var("HOME") {
        let hp = PathBuf::from(home);
        let strata_cfg = hp.join(".config/strata");
        let _ = fs::create_dir_all(&strata_cfg);
        let _ = fs::write(strata_cfg.join("current-theme"), format!("{}\n", meta.id));

        let is_gnome = env::var("XDG_CURRENT_DESKTOP")
            .map(|v| v.to_ascii_lowercase().contains("gnome"))
            .unwrap_or(false)
            || env::var("GNOME_DESKTOP_SESSION_ID").is_ok()
            || env::var("STRATA_DESKTOP_ENV").as_deref() == Ok("gnome");
        let base_themes_dir = env::var("STRATA_THEMES_DIR")
            .ok()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/run/current-system/sw/share/strata/themes"));
        let sys_theme_dir = base_themes_dir.join(meta.id);
        if sys_theme_dir.exists() {
            let kdeglobals_dst = hp.join(".config/kdeglobals");
            if !kdeglobals_dst.exists() {
                copy_if_exists(&sys_theme_dir.join("kde.colors"), &kdeglobals_dst);
            }
            let gtk_asset = if is_gnome && sys_theme_dir.join("gnome-gtk.css").exists() {
                "gnome-gtk.css"
            } else {
                "gtk.css"
            };
            copy_if_exists(
                &sys_theme_dir.join(gtk_asset),
                &hp.join(".config/gtk-3.0/gtk.css"),
            );
            copy_if_exists(
                &sys_theme_dir.join(gtk_asset),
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
                &hp.join(".config/nvim/colors/strata-current.lua"),
            );
        }

        let is_light = meta.mode == "light";
        let (gtk_theme, icon_theme) = gtk_theme_names(is_gnome, is_light);
        let prefer_dark = if is_light { "0" } else { "1" };
        for (rel, fallback) in [
            (
                ".config/gtk-3.0/settings.ini",
                "/etc/xdg/gtk-3.0/settings.ini",
            ),
            (
                ".config/gtk-4.0/settings.ini",
                "/etc/xdg/gtk-4.0/settings.ini",
            ),
        ] {
            let _ = update_gtk_settings_ini(
                &hp.join(rel),
                Path::new(fallback),
                gtk_theme,
                icon_theme,
                prefer_dark,
            );
        }
        let _ = Command::new("gsettings")
            .args([
                "set",
                "org.gnome.desktop.interface",
                "color-scheme",
                if is_light {
                    "prefer-light"
                } else {
                    "prefer-dark"
                },
            ])
            .output();
        let gnome_accent = match meta.id {
            "origin-stone" | "obsidian-cyan" | "nordic-aurora" => "teal",
            "carbon-violet" | "solar-parchment" => "purple",
            "evergreen-mist" | "sage-paper" => "green",
            "titanium-amber" | "apricot-clay" => "orange",
            "ember-rose" => "pink",
            _ => "blue",
        };
        if is_gnome {
            let _ = Command::new("gsettings")
                .args([
                    "set",
                    "org.gnome.desktop.interface",
                    "accent-color",
                    gnome_accent,
                ])
                .output();
        }

        if let Some(rgb_str) = hex_to_rgb(meta.primary) {
            let _ = Command::new("kwriteconfig6")
                .args([
                    "--file",
                    "kdeglobals",
                    "--group",
                    "General",
                    "--key",
                    "AccentColor",
                    &rgb_str,
                ])
                .output();
            let _ = Command::new("kwriteconfig6")
                .args([
                    "--file",
                    "kdeglobals",
                    "--group",
                    "General",
                    "--key",
                    "LastUsedCustomAccentColor",
                    &rgb_str,
                ])
                .output();
            let _ = Command::new("kwriteconfig6")
                .args([
                    "--file",
                    "kdeglobals",
                    "--group",
                    "General",
                    "--key",
                    "ColorScheme",
                    meta.id,
                ])
                .output();
        }

        let _ = Command::new("plasma-apply-colorscheme")
            .arg(meta.id)
            .output();

        let plasma_theme = if meta.mode == "light" {
            "breeze-light"
        } else {
            "breeze-dark"
        };
        let _ = Command::new("plasma-apply-desktoptheme")
            .arg(plasma_theme)
            .output();

        let wallpaper_path = sys_theme_dir.join("wallpaper.svg");
        let alt_wallpaper = PathBuf::from(format!(
            "/run/current-system/sw/share/wallpapers/StrataOS/contents/images/{}.svg",
            meta.id
        ));
        let chosen_wallpaper = if wallpaper_path.exists() {
            Some(wallpaper_path)
        } else if alt_wallpaper.exists() {
            Some(alt_wallpaper)
        } else {
            None
        };
        if let Some(wp) = chosen_wallpaper {
            let _ = Command::new("plasma-apply-wallpaperimage").arg(wp).output();
        }

        let _ = Command::new("pkill")
            .args(["-USR1", "-x", "kitty"])
            .output();
    }

    if persist_manifest && cfg.manifest_path.value.exists() {
        mutate_manifest(
            cfg,
            &format!("Persisted palette '{}' to manifest.json", meta.id),
            |doc| {
                doc.set_path(&["theme", "palette"], JsonValue::String(meta.id.into()));
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;
    }

    Ok(format!(
        "Applied StrataOS palette '{}' ({}){}",
        meta.name,
        meta.id,
        if persist_manifest {
            " and persisted to manifest.json"
        } else {
            ""
        }
    ))
}

fn gtk_theme_names(is_gnome: bool, is_light: bool) -> (&'static str, &'static str) {
    if is_gnome {
        ("Adwaita", "Adwaita")
    } else if is_light {
        ("Breeze", "breeze")
    } else {
        ("Breeze-Dark", "breeze-dark")
    }
}

fn hex_to_rgb(hex: &str) -> Option<String> {
    let s = hex.trim_start_matches('#');
    if s.len() == 6 {
        let r = u8::from_str_radix(&s[0..2], 16).ok()?;
        let g = u8::from_str_radix(&s[2..4], 16).ok()?;
        let b = u8::from_str_radix(&s[4..6], 16).ok()?;
        Some(format!("{},{},{}", r, g, b))
    } else {
        None
    }
}

fn update_gtk_settings_ini(
    path: &Path,
    etc_fallback: &Path,
    gtk_theme: &str,
    icon_theme: &str,
    prefer_dark: &str,
) -> std::io::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Ok(());
        }
    }
    let seed = if path.exists() {
        fs::read_to_string(path).unwrap_or_default()
    } else if etc_fallback.exists() {
        fs::read_to_string(etc_fallback).unwrap_or_default()
    } else {
        "[Settings]\n".to_string()
    };

    let mut out_lines: Vec<String> = Vec::new();
    let mut in_settings = false;
    let mut saw_settings = false;
    let mut wrote_theme = false;
    let mut wrote_icon = false;
    let mut wrote_dark = false;

    let append_missing = |out: &mut Vec<String>, wt: &mut bool, wi: &mut bool, wd: &mut bool| {
        if !*wt {
            out.push(format!("gtk-theme-name={}", gtk_theme));
            *wt = true;
        }
        if !*wi {
            out.push(format!("gtk-icon-theme-name={}", icon_theme));
            *wi = true;
        }
        if !*wd {
            out.push(format!("gtk-application-prefer-dark-theme={}", prefer_dark));
            *wd = true;
        }
    };

    for raw_line in seed.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_settings {
                append_missing(
                    &mut out_lines,
                    &mut wrote_theme,
                    &mut wrote_icon,
                    &mut wrote_dark,
                );
            }
            in_settings = trimmed.eq_ignore_ascii_case("[settings]");
            if in_settings {
                saw_settings = true;
            }
            out_lines.push(raw_line.to_string());
            continue;
        }
        if in_settings {
            if let Some((k, _)) = trimmed.split_once('=') {
                match k.trim() {
                    "gtk-theme-name" => {
                        out_lines.push(format!("gtk-theme-name={}", gtk_theme));
                        wrote_theme = true;
                        continue;
                    }
                    "gtk-icon-theme-name" => {
                        out_lines.push(format!("gtk-icon-theme-name={}", icon_theme));
                        wrote_icon = true;
                        continue;
                    }
                    "gtk-application-prefer-dark-theme" => {
                        out_lines
                            .push(format!("gtk-application-prefer-dark-theme={}", prefer_dark));
                        wrote_dark = true;
                        continue;
                    }
                    _ => {}
                }
            }
        }
        out_lines.push(raw_line.to_string());
    }

    if in_settings {
        append_missing(
            &mut out_lines,
            &mut wrote_theme,
            &mut wrote_icon,
            &mut wrote_dark,
        );
    } else if !saw_settings {
        if !out_lines.is_empty() && !out_lines.last().map(|s| s.is_empty()).unwrap_or(true) {
            out_lines.push(String::new());
        }
        out_lines.push("[Settings]".into());
        append_missing(
            &mut out_lines,
            &mut wrote_theme,
            &mut wrote_icon,
            &mut wrote_dark,
        );
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let content = format!("{}\n", out_lines.join("\n"));
    fs::write(path, content)
}

fn copy_if_exists(src: &Path, dst: &Path) {
    if src.exists() {
        if let Some(parent) = dst.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::symlink_metadata(dst).is_ok() {
            let _ = fs::remove_file(dst);
        }
        if fs::copy(src, dst).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(dst, fs::Permissions::from_mode(0o644));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConfigOverrides;
    use std::collections::BTreeMap;

    #[test]
    fn gnome_uses_adwaita_names_while_plasma_keeps_breeze() {
        assert_eq!(gtk_theme_names(true, false), ("Adwaita", "Adwaita"));
        assert_eq!(gtk_theme_names(true, true), ("Adwaita", "Adwaita"));
        assert_eq!(gtk_theme_names(false, false), ("Breeze-Dark", "breeze-dark"));
        assert_eq!(gtk_theme_names(false, true), ("Breeze", "breeze"));
    }

    #[test]
    fn test_theme_catalogue_and_tokens() {
        assert_eq!(theme_catalogue().len(), 13);
        assert!(theme_catalogue().iter().map(|t| t.id).eq(palettes().iter().copied()));
        for (id, mode) in [
            ("ember-rose", "dark"),
            ("midnight-tide", "dark"),
            ("sage-paper", "light"),
            ("apricot-clay", "light"),
        ] {
            assert_eq!(get_theme(id).id, id);
            assert_eq!(get_theme(id).mode, mode);
        }
        for t in theme_catalogue() {
            let tok = tokens_for_theme(t);
            assert_eq!(tok.is_light, t.mode == "light");
            assert!(tok.bg.a > 0.99);
            assert!(tok.fg.a > 0.99);
            assert!(tok.primary.a > 0.99);
            assert!(tok.hairline.a > 0.0 && tok.hairline.a < 1.0);
            assert!(tok.ok_fg.a > 0.99);
            assert!(tok.warn_fg.a > 0.99);
            assert!(tok.err_fg.a > 0.99);
            assert_ne!(tok.bg, tok.fg);
        }
        assert_eq!(get_theme("origin-stone").primary, "#67b7d1");
        assert_eq!(get_theme("origin-stone").mode, "dark");
        assert_eq!(get_theme("origin-linen").primary, "#27537a");
        assert_eq!(get_theme("origin-linen").mode, "light");
        assert_eq!(get_theme("obsidian-cyan").primary, "#22d3ee");
        assert_eq!(get_theme("nordic-aurora").primary, "#2dd4bf");
        assert_eq!(get_theme("carbon-violet").primary, "#c084fc");
        assert_eq!(get_theme("evergreen-mist").primary, "#4ade80");
        assert_eq!(get_theme("alabaster-ink").mode, "light");
        assert_eq!(get_theme("alabaster-ink").contrast, "17.06:1");
        assert_eq!(get_theme("solar-parchment").mode, "light");
    }

    #[test]
    fn test_apply_theme_copies_assets_and_persists() {
        struct EnvGuard {
            orig_home: Option<String>,
            orig_themes: Option<String>,
        }
        impl Drop for EnvGuard {
            fn drop(&mut self) {
                match &self.orig_home {
                    Some(v) => env::set_var("HOME", v),
                    None => env::remove_var("HOME"),
                }
                match &self.orig_themes {
                    Some(v) => env::set_var("STRATA_THEMES_DIR", v),
                    None => env::remove_var("STRATA_THEMES_DIR"),
                }
            }
        }
        let _env_guard = EnvGuard {
            orig_home: env::var("HOME").ok(),
            orig_themes: env::var("STRATA_THEMES_DIR").ok(),
        };

        let dir = env::temp_dir().join(format!("strata-theme-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mock_themes = dir.join("themes/alabaster-ink");
        let home = dir.join("home");
        fs::create_dir_all(&mock_themes).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::write(mock_themes.join("gtk.css"), "/* test */\n").unwrap();

        env::set_var("HOME", &home);
        env::set_var("STRATA_THEMES_DIR", dir.join("themes"));

        let overrides = ConfigOverrides {
            flake_dir: Some(dir.clone()),
            manifest_path: Some(dir.join("manifest.json")),
            persist_root: Some(dir.join("persist")),
            lock_file: Some(dir.join("strata.lock")),
            ..Default::default()
        };
        let cfg = AppConfig::resolve_with_env(&overrides, &BTreeMap::new()).unwrap();
        crate::state::initialize_manifest_from_template(&cfg).unwrap();

        apply_theme(&cfg, "alabaster-ink", true).unwrap();
        assert!(home.join(".config/gtk-3.0/gtk.css").exists());
        assert_eq!(current_theme_id(&cfg), "alabaster-ink");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_update_gtk_settings_ini_preserves_custom_keys() {
        let dir = env::temp_dir().join(format!("strata-gtk-ini-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let ini = dir.join("settings.ini");
        fs::write(
            &ini,
            "[Settings]\ngtk-theme-name=Breeze\ngtk-font-name=Inter 10\ngtk-enable-animations=0\n",
        )
        .unwrap();

        update_gtk_settings_ini(
            &ini,
            Path::new("/nonexistent"),
            "Breeze-Dark",
            "breeze-dark",
            "1",
        )
        .unwrap();

        let rendered = fs::read_to_string(&ini).unwrap();
        assert!(rendered.contains("gtk-theme-name=Breeze-Dark"));
        assert!(rendered.contains("gtk-icon-theme-name=breeze-dark"));
        assert!(rendered.contains("gtk-application-prefer-dark-theme=1"));
        assert!(rendered.contains("gtk-font-name=Inter 10"));
        assert!(rendered.contains("gtk-enable-animations=0"));

        let _ = fs::remove_dir_all(&dir);
    }
}
