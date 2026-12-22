//! `strata-desktop` — StrataOS Native GPUI Control Center & System Installer Binary.
//!
//! Unprivileged GPU-accelerated GUI entry point. Scoped root operations remain
//! strictly isolated in the standalone zero-GUI `strata-priv-helper` binary.

#![forbid(unsafe_code)]

use std::env;
use strata_desktop::config::{AppConfig, ConfigOverrides};
use strata_desktop::doctor::run_diagnostics;
use strata_desktop::init_check;
use strata_desktop::installer::{ensure_installer_runtime_env, run_preflight};
use strata_desktop::lifecycle::get_system_status;
use strata_desktop::theme::{get_theme, theme_catalogue, tokens_for_theme};
use strata_desktop::ui::run_app;
use strata_desktop::VERSION;

fn main() {
    ensure_installer_runtime_env();

    let cfg = match AppConfig::resolve(&ConfigOverrides::default()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("StrataOS configuration error: {}", e);
            std::process::exit(1);
        }
    };

    if env::var("STRATA_SELF_TEST").as_deref() == Ok("1") {
        let status = get_system_status(&cfg);
        let preflight = run_preflight(&cfg);
        let diag = run_diagnostics(&cfg, false, false);
        for t in theme_catalogue() {
            let tokens = tokens_for_theme(get_theme(t.id));
            assert!(tokens.window_bg.a > 0.0 && tokens.fg.a > 0.0 && tokens.accent.a > 0.0);
        }
        println!(
            "strata-desktop {} self-test OK (edition={}, host={}, checks={}, disks={}, guard={})",
            VERSION,
            status.edition,
            status.hostname,
            diag.checks.len(),
            preflight.disks.len(),
            preflight.resource_profile.summary
        );
        return;
    }

    if !init_check() {
        eprintln!(
            "strata-desktop {}: unable to detect a Wayland or X11 display server (ensure WAYLAND_DISPLAY or DISPLAY is set).",
            VERSION
        );
        std::process::exit(1);
    }

    let installer_mode = env::var("STRATA_INSTALLER_MODE").as_deref() == Ok("1");
    let initial_page = if installer_mode {
        "installer".to_string()
    } else {
        env::var("STRATA_PAGE")
            .ok()
            .filter(|s| !s.trim().is_empty() && s != "installer")
            .unwrap_or_else(|| "overview".to_string())
    };

    let auto_close_ms = env::var("STRATA_AUTO_CLOSE_MS")
        .ok()
        .and_then(|s| s.parse::<u32>().ok());

    let code = run_app(cfg, initial_page, installer_mode, auto_close_ms);
    std::process::exit(code);
}
