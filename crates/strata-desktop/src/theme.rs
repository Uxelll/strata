//! StrataOS Multi-Toolkit Runtime Theme Engine & Minimalist Technical Workbench GTK 4 Design System.
//! Preserves all 7 WCAG 2.1 AA/AAA dual-polarity palettes (5 Dark Architectural + 2 Daylight)
//! and synchronizes them across KDE Plasma 6, GTK 3/4, Kitty, btop, Neovim, and `strata-desktop`.

use crate::config::AppConfig;
use crate::contract::palettes;
use crate::json::JsonValue;
use crate::state::{load_manifest, mutate_manifest};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

const THEMES_JSON: &str = include_str!(env!("STRATA_THEMES_JSON"));

#[derive(Clone, Debug)]
pub struct ThemeMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub mode: &'static str,
    pub family: &'static str,
    pub bg0: &'static str,
    pub fg0: &'static str,
    pub surface: &'static str,
    pub surface_alt: &'static str,
    pub muted: &'static str,
    pub primary: &'static str,
    pub contrast: &'static str,
    pub description: &'static str,
}

fn leak_field(obj: &JsonValue, key: &str, fallback: &str) -> &'static str {
    let val = obj
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or(fallback);
    Box::leak(val.to_string().into_boxed_str())
}

static THEMES: OnceLock<&'static [ThemeMeta]> = OnceLock::new();

pub fn theme_catalogue() -> &'static [ThemeMeta] {
    *THEMES.get_or_init(|| {
        let doc = JsonValue::parse(THEMES_JSON)
            .expect("embedded STRATA_THEMES_JSON must be valid JSON");
        let arr = doc
            .as_array()
            .expect("embedded STRATA_THEMES_JSON must be a JSON array");
        let items: Vec<ThemeMeta> = arr
            .iter()
            .map(|t| ThemeMeta {
                id: leak_field(t, "id", "obsidian-cyan"),
                name: leak_field(t, "name", "Obsidian Cyan"),
                mode: leak_field(t, "mode", "dark"),
                family: leak_field(t, "family", ""),
                bg0: leak_field(t, "bg0", "#0b0f17"),
                fg0: leak_field(t, "fg0", "#e2e8f0"),
                surface: leak_field(t, "surface", "#151c28"),
                surface_alt: leak_field(t, "surface_alt", "#1e293b"),
                muted: leak_field(t, "muted", "#7c8ba1"),
                primary: leak_field(t, "primary", "#22d3ee"),
                contrast: leak_field(t, "contrast", "15.41:1"),
                description: leak_field(t, "description", ""),
            })
            .collect();
        Box::leak(items.into_boxed_slice())
    })
}

pub fn get_theme(id: &str) -> &'static ThemeMeta {
    let cat = theme_catalogue();
    cat.iter().find(|t| t.id == id).unwrap_or(&cat[0])
}

fn hex_to_rgba(hex: &str, alpha: f32) -> String {
    let s = hex.trim_start_matches('#');
    if s.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        ) {
            return format!("rgba({}, {}, {}, {:.2})", r, g, b, alpha);
        }
    }
    hex.to_string()
}

/// Generates the complete Minimalist Technical Workbench GTK 4 stylesheet
/// dynamically from any of the 7 dual-polarity WCAG 2.1 AAA palettes.
pub fn generate_gtk4_app_css(meta: &ThemeMeta) -> String {
    let is_light = meta.mode == "light";
    let (ok_bg, ok_fg, ok_border, warn_bg, warn_fg, warn_border, err_bg, err_fg, err_border) =
        if is_light {
            (
                "rgba(4, 120, 87, 0.10)",
                "#047857",
                "rgba(4, 120, 87, 0.30)",
                "rgba(148, 98, 5, 0.11)",
                "#946205",
                "rgba(148, 98, 5, 0.32)",
                "rgba(185, 28, 28, 0.10)",
                "#b91c1c",
                "rgba(185, 28, 28, 0.30)",
            )
        } else {
            (
                "rgba(52, 211, 153, 0.12)",
                "#34d399",
                "rgba(52, 211, 153, 0.30)",
                "rgba(251, 191, 36, 0.12)",
                "#fbbf24",
                "rgba(251, 191, 36, 0.30)",
                "rgba(248, 113, 113, 0.13)",
                "#f87171",
                "rgba(248, 113, 113, 0.32)",
            )
        };

    let hairline = hex_to_rgba(meta.fg0, if is_light { 0.11 } else { 0.09 });
    let hairline_strong = hex_to_rgba(meta.fg0, if is_light { 0.20 } else { 0.16 });
    let hover_wash = hex_to_rgba(meta.fg0, if is_light { 0.04 } else { 0.06 });
    let active_wash = hex_to_rgba(meta.fg0, if is_light { 0.08 } else { 0.10 });
    let close_hover = if is_light {
        "rgba(185, 28, 28, 0.14)"
    } else {
        "rgba(248, 113, 113, 0.20)"
    };

    let primary_soft = hex_to_rgba(meta.primary, if is_light { 0.09 } else { 0.13 });
    let primary_hover = hex_to_rgba(meta.primary, if is_light { 0.15 } else { 0.20 });
    let primary_border = hex_to_rgba(meta.primary, if is_light { 0.36 } else { 0.42 });
    let panel_bg = if is_light { "#ffffff" } else { meta.surface };
    let inset_bg = if is_light { meta.surface } else { meta.bg0 };

    let mut swatch_css = String::new();
    for t in theme_catalogue() {
        swatch_css.push_str(&format!(
            ".strata-swatch-{id}-bg {{ background-color: {bg}; }}\n\
             .strata-swatch-{id}-surface {{ background-color: {surf}; }}\n\
             .strata-swatch-{id}-primary {{ background-color: {pri}; }}\n\
             .strata-swatch-{id}-fg {{ background-color: {fg}; }}\n",
            id = t.id,
            bg = t.bg0,
            surf = t.surface,
            pri = t.primary,
            fg = t.fg0,
        ));
    }

    format!(
        r#"/* StrataOS Minimalist Technical Workbench — Palette: {pal_id} ({pal_mode}) */
@define-color accent_color {primary};
@define-color accent_bg_color {primary};
@define-color accent_fg_color {accent_fg};
@define-color window_bg_color {bg0};
@define-color window_fg_color {fg0};
@define-color view_bg_color {bg0};
@define-color view_fg_color {fg0};
@define-color headerbar_bg_color {surface};
@define-color headerbar_fg_color {fg0};
@define-color card_bg_color {panel_bg};
@define-color card_fg_color {fg0};
@define-color popover_bg_color {panel_bg};
@define-color popover_fg_color {fg0};

window.strata-window,
.strata-window {{
    background-color: {bg0};
    color: {fg0};
    font-family: "Inter", "Noto Sans", sans-serif;
    font-size: 13px;
}}

/* ── Top Workbench Header ─────────────────────────────────────────────────── */
headerbar.strata-header {{
    background-color: {surface};
    background-image: none;
    color: {fg0};
    border-bottom: 1px solid {hairline};
    box-shadow: none;
    min-height: 46px;
    padding: 0 10px;
}}
headerbar.strata-header windowcontrols {{
    border-spacing: 4px;
}}
headerbar.strata-header windowcontrols > button {{
    background-color: transparent;
    background-image: none;
    color: {muted};
    border: none;
    border-radius: 6px;
    min-width: 28px;
    min-height: 28px;
    padding: 0;
    box-shadow: none;
}}
headerbar.strata-header windowcontrols > button:hover {{
    background-color: {hover_wash};
    color: {fg0};
}}
headerbar.strata-header windowcontrols > button.close:hover {{
    background-color: {close_hover};
    color: {err_fg};
}}

.strata-breadcrumb-root {{
    font-size: 12.5px;
    font-weight: 700;
    color: {fg0};
    letter-spacing: -0.01em;
}}
.strata-breadcrumb-sep {{
    font-size: 12px;
    color: {muted};
}}
.strata-breadcrumb-page {{
    font-size: 12.5px;
    font-weight: 500;
    color: {muted};
}}

/* Command Palette trigger button in header */
button.strata-cmd-trigger {{
    background-color: {inset_bg};
    background-image: none;
    color: {muted};
    border: 1px solid {hairline};
    border-radius: 6px;
    padding: 4px 10px;
    min-height: 28px;
    min-width: 180px;
    box-shadow: none;
    transition: border-color 120ms ease, background-color 120ms ease;
}}
button.strata-cmd-trigger:hover {{
    background-color: {hover_wash};
    border-color: {hairline_strong};
    color: {fg0};
}}
.strata-kbd {{
    font-family: "JetBrainsMono Nerd Font", "JetBrains Mono", monospace;
    font-size: 10.5px;
    font-weight: 600;
    color: {muted};
    background-color: {surface};
    border: 1px solid {hairline};
    border-radius: 4px;
    padding: 1px 5px;
}}

/* State Sync & Simulation Indicators in Header */
button.strata-sync-pill {{
    background-color: {ok_bg};
    background-image: none;
    color: {ok_fg};
    border: 1px solid {ok_border};
    border-radius: 6px;
    padding: 3px 9px;
    min-height: 26px;
    font-size: 11.5px;
    font-weight: 600;
    box-shadow: none;
}}
button.strata-sync-pill.strata-sync-pending {{
    background-color: {warn_bg};
    color: {warn_fg};
    border-color: {warn_border};
}}
button.strata-sync-pill.strata-sync-error {{
    background-color: {err_bg};
    color: {err_fg};
    border-color: {err_border};
}}
button.strata-sync-pill:hover {{
    border-color: {primary};
}}

.strata-sim-pill {{
    background-color: {inset_bg};
    border: 1px solid {hairline};
    border-radius: 6px;
    padding: 2px 8px;
    min-height: 26px;
}}
.strata-sim-pill-active {{
    background-color: {warn_bg};
    border-color: {warn_border};
}}
.strata-sim-pill-active label {{
    color: {warn_fg};
    font-weight: 600;
}}

/* ── Persistent Technical Sidebar ─────────────────────────────────────────── */
.strata-sidebar-shell {{
    background-color: {surface};
    border-right: 1px solid {hairline};
}}
.strata-sidebar {{
    background-color: {surface};
    padding: 10px 8px 12px 8px;
}}
.strata-sidebar-identity {{
    padding: 6px 10px 10px 10px;
    margin-bottom: 4px;
    border-bottom: 1px solid {hairline};
}}
.strata-brand-title {{
    font-size: 13.5px;
    font-weight: 700;
    color: {fg0};
    letter-spacing: -0.01em;
}}
.strata-brand-meta {{
    font-family: "JetBrainsMono Nerd Font", "JetBrains Mono", monospace;
    font-size: 11px;
    color: {muted};
}}
.strata-nav-group {{
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.09em;
    color: {muted};
    padding: 12px 10px 4px 10px;
}}
button.strata-nav-btn {{
    background-color: transparent;
    background-image: none;
    color: {fg0};
    border: none;
    border-left: 2px solid transparent;
    border-radius: 0 6px 6px 0;
    padding: 6px 10px;
    margin: 1px 0;
    font-size: 12.5px;
    font-weight: 500;
    min-height: 30px;
    box-shadow: none;
    transition: background-color 110ms ease, color 110ms ease, border-color 110ms ease;
}}
button.strata-nav-btn:hover {{
    background-color: {hover_wash};
}}
button.strata-nav-btn.strata-nav-active {{
    background-color: {primary_soft};
    color: {primary};
    border-left: 2px solid {primary};
    font-weight: 600;
}}
.strata-nav-badge {{
    font-family: "JetBrainsMono Nerd Font", "JetBrains Mono", monospace;
    font-size: 10px;
    font-weight: 700;
    padding: 1px 6px;
    border-radius: 4px;
    background-color: {surface_alt};
    color: {muted};
}}
.strata-nav-badge-warn {{
    background-color: {warn_bg};
    color: {warn_fg};
}}
.strata-nav-badge-fail {{
    background-color: {err_bg};
    color: {err_fg};
}}
.strata-nav-badge-ok {{
    background-color: {ok_bg};
    color: {ok_fg};
}}

.strata-sidebar-footer {{
    background-color: {surface};
    border-top: 1px solid {hairline};
    padding: 8px 10px;
}}

/* ── Typography & Swiss Hierarchy ─────────────────────────────────────────── */
.strata-title {{
    font-size: 20px;
    font-weight: 700;
    color: {fg0};
    letter-spacing: -0.02em;
}}
.strata-page-subtitle {{
    font-size: 12.5px;
    color: {muted};
}}
.strata-page-header {{
    padding-bottom: 12px;
    border-bottom: 1px solid {hairline};
}}
.strata-section {{
    font-size: 13.5px;
    font-weight: 700;
    color: {fg0};
    letter-spacing: -0.01em;
}}
.strata-eyebrow {{
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.09em;
    color: {muted};
}}
.strata-muted {{
    color: {muted};
    font-size: 12px;
}}
.strata-mono {{
    font-family: "JetBrainsMono Nerd Font", "JetBrains Mono", monospace;
    font-size: 12px;
}}
.strata-stat-val {{
    font-family: "JetBrainsMono Nerd Font", "JetBrains Mono", monospace;
    font-size: 20px;
    font-weight: 700;
    color: {fg0};
    letter-spacing: -0.02em;
}}
.strata-stat-val-ok {{
    color: {ok_fg};
}}
.strata-stat-val-warn {{
    color: {warn_fg};
}}
.strata-stat-val-fail {{
    color: {err_fg};
}}

/* ── Structural Workbench Panels & Rows ───────────────────────────────────── */
.strata-panel,
.strata-card {{
    background-color: {panel_bg};
    border: 1px solid {hairline};
    border-radius: 8px;
    padding: 16px 18px;
}}
.strata-panel-active,
.strata-card-active {{
    border-color: {primary};
    background-color: {panel_bg};
}}
.strata-panel-inset {{
    background-color: {inset_bg};
    border: 1px solid {hairline};
    border-radius: 6px;
    padding: 12px 14px;
}}
.strata-metric-card,
.strata-stat-tile {{
    background-color: {panel_bg};
    border: 1px solid {hairline};
    border-radius: 8px;
    padding: 12px 14px;
}}
.strata-stage-card {{
    background-color: {panel_bg};
    border: 1px solid {hairline};
    border-top: 2px solid {hairline_strong};
    border-radius: 8px;
    padding: 14px 16px;
}}
.strata-stage-ok {{
    border-top-color: {ok_fg};
}}
.strata-stage-warn {{
    border-top-color: {warn_fg};
}}
.strata-stage-fail {{
    border-top-color: {err_fg};
}}
.strata-stage-primary {{
    border-top-color: {primary};
}}

.strata-list-row {{
    background-color: {inset_bg};
    border: 1px solid {hairline};
    border-radius: 6px;
    padding: 8px 12px;
    transition: border-color 110ms ease, background-color 110ms ease;
}}
.strata-list-row:hover {{
    border-color: {hairline_strong};
}}

.strata-kv-key {{
    font-size: 12px;
    font-weight: 500;
    color: {muted};
}}

/* Persistence vs Ephemeral Zone Clarity */
.strata-zone-persist {{
    background-color: {ok_bg};
    border: 1px solid {ok_border};
    border-left: 3px solid {ok_fg};
    border-radius: 6px;
    padding: 12px 14px;
}}
.strata-zone-ephemeral {{
    background-color: {warn_bg};
    border: 1px solid {warn_border};
    border-left: 3px solid {warn_fg};
    border-radius: 6px;
    padding: 12px 14px;
}}
.strata-danger-callout {{
    background-color: {err_bg};
    border: 1px solid {err_border};
    border-left: 3px solid {err_fg};
    border-radius: 6px;
    padding: 10px 14px;
}}

/* ── Code Pills, Semantic Badges & Swatches ───────────────────────────────── */
.strata-code-pill {{
    font-family: "JetBrainsMono Nerd Font", "JetBrains Mono", monospace;
    font-size: 11.5px;
    font-weight: 600;
    background-color: {surface_alt};
    color: {fg0};
    border: 1px solid {hairline};
    border-radius: 4px;
    padding: 2px 7px;
}}
.strata-badge {{
    border-radius: 4px;
    padding: 2px 8px;
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.04em;
}}
.strata-badge-ok {{
    background-color: {ok_bg};
    color: {ok_fg};
    border: 1px solid {ok_border};
}}
.strata-badge-warn {{
    background-color: {warn_bg};
    color: {warn_fg};
    border: 1px solid {warn_border};
}}
.strata-badge-fail {{
    background-color: {err_bg};
    color: {err_fg};
    border: 1px solid {err_border};
}}
.strata-badge-info {{
    background-color: {primary_soft};
    color: {primary};
    border: 1px solid {primary_border};
}}

.strata-swatch-bar {{
    border: 1px solid {hairline_strong};
    border-radius: 5px;
}}
.strata-swatch {{
    min-width: 24px;
    min-height: 16px;
}}
.strata-swatch-bar > .strata-swatch:first-child {{
    border-top-left-radius: 4px;
    border-bottom-left-radius: 4px;
}}
.strata-swatch-bar > .strata-swatch:last-child {{
    border-top-right-radius: 4px;
    border-bottom-right-radius: 4px;
}}
{swatch_css}

/* ── Empty States & Status Strip ──────────────────────────────────────────── */
.strata-empty-state {{
    background-color: {inset_bg};
    border: 1px dashed {hairline_strong};
    border-radius: 6px;
    padding: 20px 18px;
}}
.strata-status-strip {{
    padding: 7px 16px;
    border-bottom: 1px solid {hairline};
    font-size: 12.5px;
}}
.strata-status-ok {{
    background-color: {ok_bg};
    color: {ok_fg};
    border-bottom-color: {ok_border};
}}
.strata-status-fail {{
    background-color: {err_bg};
    color: {err_fg};
    border-bottom-color: {err_border};
}}

/* ── Buttons (Scoped for GNOME/KDE CSD Safety) ────────────────────────────── */
button.strata-btn {{
    background-color: {surface_alt};
    background-image: none;
    color: {fg0};
    border: 1px solid {hairline_strong};
    border-radius: 6px;
    padding: 6px 12px;
    font-size: 12.5px;
    font-weight: 500;
    min-height: 30px;
    box-shadow: none;
    transition: background-color 110ms ease, border-color 110ms ease;
}}
button.strata-btn:hover {{
    background-color: {active_wash};
    border-color: {primary_border};
}}
button.strata-btn:disabled {{
    opacity: 0.45;
}}

button.strata-primary-btn {{
    background-color: {primary};
    background-image: none;
    color: {accent_fg};
    border: 1px solid {primary};
    border-radius: 6px;
    padding: 6px 14px;
    font-size: 12.5px;
    font-weight: 700;
    min-height: 30px;
    box-shadow: none;
    transition: opacity 110ms ease;
}}
button.strata-primary-btn:hover {{
    opacity: 0.90;
}}
button.strata-primary-btn:disabled {{
    opacity: 0.45;
}}

button.strata-tonal-btn {{
    background-color: {primary_soft};
    background-image: none;
    color: {primary};
    border: 1px solid {primary_border};
    border-radius: 6px;
    padding: 6px 12px;
    font-size: 12.5px;
    font-weight: 600;
    min-height: 30px;
    box-shadow: none;
    transition: background-color 110ms ease;
}}
button.strata-tonal-btn:hover {{
    background-color: {primary_hover};
}}
button.strata-tonal-btn:disabled {{
    opacity: 0.45;
}}

button.strata-danger-btn {{
    background-color: {err_bg};
    background-image: none;
    color: {err_fg};
    border: 1px solid {err_border};
    border-radius: 6px;
    padding: 6px 12px;
    font-size: 12.5px;
    font-weight: 600;
    min-height: 30px;
    box-shadow: none;
    transition: background-color 110ms ease, border-color 110ms ease;
}}
button.strata-danger-btn:hover {{
    border-color: {err_fg};
}}

button.strata-chip-btn {{
    background-color: {inset_bg};
    background-image: none;
    color: {fg0};
    border: 1px solid {hairline_strong};
    border-radius: 5px;
    padding: 3px 9px;
    font-family: "JetBrainsMono Nerd Font", "JetBrains Mono", monospace;
    font-size: 11.5px;
    font-weight: 500;
    min-height: 24px;
    box-shadow: none;
}}
button.strata-chip-btn:hover {{
    background-color: {primary_soft};
    border-color: {primary_border};
    color: {primary};
}}
button.strata-chip-active {{
    background-color: {primary_soft};
    border-color: {primary};
    color: {primary};
    font-weight: 700;
}}

button.strata-icon-btn {{
    background-color: transparent;
    background-image: none;
    color: {muted};
    border: 1px solid transparent;
    border-radius: 6px;
    min-width: 30px;
    min-height: 30px;
    padding: 4px;
    box-shadow: none;
}}
button.strata-icon-btn:hover {{
    background-color: {hover_wash};
    border-color: {hairline};
    color: {fg0};
}}

/* Accessible keyboard focus indicator across all themes */
button:focus-visible,
entry:focus-visible,
passwordentry:focus-visible,
dropdown > button:focus-visible,
switch:focus-visible,
checkbutton:focus-visible {{
    outline: 2px solid {primary};
    outline-offset: 1px;
}}

/* ── Command Palette Modal ────────────────────────────────────────────────── */
window.strata-cmd-modal {{
    background-color: {panel_bg};
    color: {fg0};
    border: 1px solid {hairline_strong};
}}
button.strata-cmd-row {{
    background-color: transparent;
    background-image: none;
    color: {fg0};
    border: 1px solid transparent;
    border-radius: 6px;
    padding: 7px 10px;
    box-shadow: none;
}}
button.strata-cmd-row:hover {{
    background-color: {primary_soft};
    border-color: {primary_border};
}}

/* ── Form Controls (GNOME Adwaita & KDE Breeze Safe) ──────────────────────── */
entry,
passwordentry,
spinbutton {{
    background-color: {inset_bg};
    background-image: none;
    color: {fg0};
    caret-color: {primary};
    border: 1px solid {hairline_strong};
    border-radius: 6px;
    padding: 4px 10px;
    min-height: 32px;
    box-shadow: none;
}}
entry:focus-within,
passwordentry:focus-within,
spinbutton:focus-within {{
    border-color: {primary};
}}
entry text,
passwordentry text,
spinbutton text {{
    color: {fg0};
    background-color: transparent;
}}
entry placeholder,
passwordentry placeholder {{
    color: {muted};
}}
spinbutton > button {{
    background-color: transparent;
    background-image: none;
    color: {muted};
    border: none;
    border-radius: 4px;
    min-width: 24px;
    min-height: 24px;
    padding: 0;
    box-shadow: none;
}}
spinbutton > button:hover {{
    background-color: {hover_wash};
    color: {fg0};
}}

dropdown > button {{
    background-color: {inset_bg};
    background-image: none;
    color: {fg0};
    border: 1px solid {hairline_strong};
    border-radius: 6px;
    padding: 4px 10px;
    min-height: 32px;
    box-shadow: none;
}}
dropdown > button:hover {{
    border-color: {primary_border};
}}
popover > contents {{
    background-color: {panel_bg};
    color: {fg0};
    border: 1px solid {hairline_strong};
    border-radius: 8px;
    padding: 4px;
}}
popover listview {{
    background-color: transparent;
    color: {fg0};
}}
popover listview > row {{
    border-radius: 5px;
    padding: 5px 10px;
    color: {fg0};
}}
popover listview > row:hover {{
    background-color: {hover_wash};
}}
popover listview > row:selected {{
    background-color: {primary_soft};
    color: {primary};
}}

checkbutton {{
    color: {fg0};
    border-spacing: 8px;
}}
checkbutton > check {{
    background-color: {inset_bg};
    background-image: none;
    border: 1px solid {hairline_strong};
    border-radius: 4px;
    min-width: 16px;
    min-height: 16px;
}}
checkbutton > check:checked {{
    background-color: {primary};
    border-color: {primary};
    color: {accent_fg};
}}

switch {{
    background-color: {surface_alt};
    background-image: none;
    border: 1px solid {hairline_strong};
    border-radius: 999px;
    min-width: 40px;
    min-height: 22px;
    padding: 2px;
    transition: background-color 130ms ease, border-color 130ms ease;
}}
switch > slider {{
    background-color: {fg0};
    background-image: none;
    border-radius: 999px;
    min-width: 16px;
    min-height: 16px;
    margin: 0;
    box-shadow: none;
}}
switch:checked {{
    background-color: {primary};
    border-color: {primary};
}}
switch:checked > slider {{
    background-color: {accent_fg};
}}

/* ── Tabs, Disclosures, Logs & Progress ───────────────────────────────────── */
notebook > header {{
    background-color: transparent;
    border-bottom: 1px solid {hairline};
}}
notebook > header > tabs > tab {{
    color: {muted};
    padding: 8px 14px;
    border-bottom: 2px solid transparent;
    font-size: 12.5px;
    font-weight: 600;
}}
notebook > header > tabs > tab:hover {{
    color: {fg0};
    background-color: {hover_wash};
}}
notebook > header > tabs > tab:checked {{
    color: {primary};
    border-bottom: 2px solid {primary};
}}
notebook > stack {{
    background-color: transparent;
}}

expander-widget > box > title {{
    color: {fg0};
    font-size: 12.5px;
    font-weight: 600;
    padding: 6px 8px;
    border-radius: 6px;
}}
expander-widget > box > title:hover {{
    background-color: {hover_wash};
}}

textview.strata-log-view,
textview.strata-log-view text {{
    background-color: {inset_bg};
    color: {fg0};
    font-family: "JetBrainsMono Nerd Font", "JetBrains Mono", monospace;
    font-size: 11.5px;
}}

progressbar {{
    color: {fg0};
    font-family: "JetBrainsMono Nerd Font", "JetBrains Mono", monospace;
    font-size: 11px;
}}
progressbar trough {{
    background-color: {inset_bg};
    border: 1px solid {hairline};
    border-radius: 4px;
    min-height: 6px;
}}
progressbar progress {{
    background-color: {primary};
    border-radius: 4px;
    min-height: 6px;
}}
spinner {{
    color: {primary};
}}

tooltip, tooltip.background {{
    background-color: {panel_bg};
    color: {fg0};
    border: 1px solid {hairline_strong};
    border-radius: 6px;
    padding: 5px 9px;
    font-size: 12px;
}}
scrollbar slider {{
    background-color: {hairline_strong};
    border: none;
    margin: 2px;
    border-radius: 999px;
    min-width: 6px;
    min-height: 6px;
}}
scrollbar slider:hover {{
    background-color: {muted};
}}
separator {{
    background-color: {hairline};
    min-height: 1px;
    min-width: 1px;
}}
flowboxchild {{
    padding: 0;
    margin: 0;
    background-color: transparent;
    border: none;
}}

/* ── Resizable Workspace / Diagnostics Paned Divider & Console Drawer ─────── */
paned.strata-workspace-paned > separator {{
    background-color: {hairline};
    min-height: 5px;
    transition: background-color 120ms ease;
}}
paned.strata-workspace-paned > separator:hover {{
    background-color: {primary_border};
}}
.strata-console {{
    background-color: {surface};
    padding: 4px 14px;
}}
.strata-console-bar {{
    min-height: 30px;
}}
"#,
        pal_id = meta.id,
        pal_mode = meta.mode,
        bg0 = meta.bg0,
        fg0 = meta.fg0,
        primary = meta.primary,
        surface = meta.surface,
        panel_bg = panel_bg,
        inset_bg = inset_bg,
        surface_alt = meta.surface_alt,
        muted = meta.muted,
        accent_fg = meta.bg0,
        hairline = hairline,
        hairline_strong = hairline_strong,
        hover_wash = hover_wash,
        active_wash = active_wash,
        close_hover = close_hover,
        primary_soft = primary_soft,
        primary_hover = primary_hover,
        primary_border = primary_border,
        swatch_css = swatch_css,
        ok_bg = ok_bg,
        ok_fg = ok_fg,
        ok_border = ok_border,
        warn_bg = warn_bg,
        warn_fg = warn_fg,
        warn_border = warn_border,
        err_bg = err_bg,
        err_fg = err_fg,
        err_border = err_border,
    )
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
    }
    "obsidian-cyan".to_string()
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
        let _ = fs::write(
            strata_cfg.join("current-theme"),
            format!("{}\n", meta.id),
        );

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
                &hp.join(".config/nvim/colors/strata-current.lua"),
            );
        }

        let is_light = meta.mode == "light";
        let gtk_theme = if is_light { "Breeze" } else { "Breeze-Dark" };
        let icon_theme = if is_light { "breeze" } else { "breeze-dark" };
        let prefer_dark = if is_light { "0" } else { "1" };
        for (rel, fallback) in [
            (".config/gtk-3.0/settings.ini", "/etc/xdg/gtk-3.0/settings.ini"),
            (".config/gtk-4.0/settings.ini", "/etc/xdg/gtk-4.0/settings.ini"),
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
                if is_light { "prefer-light" } else { "prefer-dark" },
            ])
            .output();

        if let Some(rgb) = hex_to_rgb(meta.primary) {
            let _ = Command::new("kwriteconfig6")
                .args(["--file", "kdeglobals", "--group", "General", "--key", "AccentColor", &rgb])
                .output();
            let _ = Command::new("kwriteconfig6")
                .args([
                    "--file",
                    "kdeglobals",
                    "--group",
                    "General",
                    "--key",
                    "LastUsedCustomAccentColor",
                    &rgb,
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
            let _ = Command::new("plasma-apply-wallpaperimage")
                .arg(wp)
                .output();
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
                append_missing(&mut out_lines, &mut wrote_theme, &mut wrote_icon, &mut wrote_dark);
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
                        out_lines.push(format!("gtk-application-prefer-dark-theme={}", prefer_dark));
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
        append_missing(&mut out_lines, &mut wrote_theme, &mut wrote_icon, &mut wrote_dark);
    } else if !saw_settings {
        if !out_lines.is_empty() && !out_lines.last().map(|s| s.is_empty()).unwrap_or(true) {
            out_lines.push(String::new());
        }
        out_lines.push("[Settings]".into());
        append_missing(&mut out_lines, &mut wrote_theme, &mut wrote_icon, &mut wrote_dark);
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
    fn test_theme_catalogue_and_css() {
        assert_eq!(theme_catalogue().len(), 7);
        for t in theme_catalogue() {
            let css = generate_gtk4_app_css(t);
            assert!(css.contains(t.bg0));
            assert!(css.contains(t.fg0));
            assert!(css.contains(t.surface));
            assert!(css.contains(t.surface_alt));
            assert!(css.contains(t.muted));
            assert!(css.contains(t.primary));
            assert!(css.contains(".strata-panel"));
            assert!(css.contains(".strata-list-row"));
            assert!(css.contains(".strata-empty-state"));
            assert!(css.contains(".strata-zone-persist"));
            assert!(css.contains(".strata-zone-ephemeral"));
            assert!(css.contains("button.strata-tonal-btn"));
            assert!(css.contains("button.strata-chip-btn"));
            assert!(css.contains("button.strata-cmd-trigger"));
            assert!(css.contains(&format!(".strata-swatch-{}-primary", t.id)));
            // GNOME / KDE compatibility & accessibility selectors
            assert!(css.contains("headerbar.strata-header windowcontrols > button"));
            assert!(css.contains("passwordentry"));
            assert!(css.contains("textview.strata-log-view text"));
            assert!(css.contains("popover > contents"));
            assert!(css.contains("checkbutton > check"));
            assert!(css.contains("switch > slider"));
            assert!(css.contains(":focus-visible"));
            assert!(css.contains("paned.strata-workspace-paned > separator"));
            assert!(css.contains("flowboxchild"));
        }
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
