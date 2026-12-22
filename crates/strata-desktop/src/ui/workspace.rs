//! Single-workspace task home: state board, intent queue, contextual layers, change cart.

use super::design_system::{generation_label, icon};
use super::StrataApp;
use crate::lifecycle::{
    build_and_preview_closure, get_manifest_diff, get_system_status, DiffChange, PendingState,
};
use crate::snapshot::create_snapshot;
use crate::theme::DesignTokens;
use gpui::{
    div, hsla, prelude::*, px, AnyElement, Context, ElementId, FontWeight, Hsla, MouseButton,
    SharedString, Stateful, Window,
};
use std::collections::HashSet;

#[derive(Clone, Copy)]
struct TaskSpec {
    id: &'static str,
    title: &'static str,
    sub: &'static str,
    icon_name: &'static str,
    group: &'static str,
    keywords: &'static str,
}

const TASKS: &[TaskSpec] = &[
    TaskSpec {
        id: "lifecycle",
        title: "Update and switch",
        sub: "Build, preview, switch, roll back, and clean generations",
        icon_name: "updates",
        group: "System & maintenance",
        keywords: "update rebuild switch boot generation rollback clean nix flake",
    },
    TaskSpec {
        id: "diagnostics",
        title: "Check device health",
        sub: "System health, drift, and configuration checks",
        icon_name: "health",
        group: "System & maintenance",
        keywords: "diagnostics doctor health audit drift repair",
    },
    TaskSpec {
        id: "snapshots",
        title: "Save or restore state",
        sub: "Snapshots, recovery policy, prune, and restore paths",
        icon_name: "history",
        group: "System & maintenance",
        keywords: "snapshots btrfs restore recovery policy prune persist",
    },
    TaskSpec {
        id: "packages",
        title: "Add or remove apps",
        sub: "Discover software, change sources, or add exact names",
        icon_name: "apps",
        group: "Software & appearance",
        keywords: "apps packages install remove discover sources dev environments verify import export",
    },
    TaskSpec {
        id: "profiles",
        title: "Tune how this computer is used",
        sub: "Profile, enabled features, and configuration checks",
        icon_name: "sliders",
        group: "Software & appearance",
        keywords: "usage profiles features gaming laptop workstation server performance validate",
    },
    TaskSpec {
        id: "themes",
        title: "Make it yours",
        sub: "Colors, contrast, and desktop appearance",
        icon_name: "palette",
        group: "Software & appearance",
        keywords: "appearance theme palette light dark style contrast",
    },
    TaskSpec {
        id: "security",
        title: "Protect this computer",
        sub: "Firewall, SSH access, accounts, and device protections",
        icon_name: "shield",
        group: "Access, data & hardware",
        keywords: "security hardening firewall ssh keys users password apparmor usbguard fido2",
    },
    TaskSpec {
        id: "persistence",
        title: "Keep files across restarts",
        sub: "Persistence presets and custom directory rules",
        icon_name: "archive",
        group: "Access, data & hardware",
        keywords: "persistence persist bind mount directory file preset",
    },
    TaskSpec {
        id: "settings",
        title: "Configure hardware and system",
        sub: "Storage, graphics, network, kernel, and manifest",
        icon_name: "settings",
        group: "Access, data & hardware",
        keywords: "advanced settings hardware storage graphics network performance manifest environment",
    },
];

const UP_NEXT: &[&str] = &[
    "security",
    "packages",
    "profiles",
    "themes",
    "snapshots",
    "diagnostics",
];

const COMPLETION_UP_NEXT: &[&str] = &["diagnostics", "persistence", "settings"];

const TASK_GROUPS: &[&str] = &[
    "System & maintenance",
    "Software & appearance",
    "Access, data & hardware",
];

fn task_spec(id: &str) -> Option<&'static TaskSpec> {
    TASKS.iter().find(|t| t.id == id)
}

fn hairline(t: &DesignTokens, alpha: f32) -> Hsla {
    if t.is_light {
        hsla(0.0, 0.0, 0.0, alpha)
    } else {
        hsla(0.0, 0.0, 1.0, alpha)
    }
}

fn soft_bg(t: &DesignTokens) -> Hsla {
    hairline(t, if t.is_light { 0.028 } else { 0.022 })
}

fn strong_border(t: &DesignTokens) -> Hsla {
    hairline(t, if t.is_light { 0.17 } else { 0.16 })
}

fn ok_border(t: &DesignTokens) -> Hsla {
    gpui::hsla(t.success.h, t.success.s, t.success.l, 0.34)
}

fn warn_border(t: &DesignTokens) -> Hsla {
    gpui::hsla(t.warning.h, t.warning.s, t.warning.l, 0.30)
}

#[derive(Clone, Copy)]
enum LayerDismiss {
    Tool,
    Tasks,
    Cart,
}

#[derive(Clone, Copy)]
enum WBtn {
    Primary,
    Regular,
    Ghost,
    Danger,
}

fn ws_btn(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    kind: WBtn,
    compact: bool,
    t: &DesignTokens,
) -> Stateful<gpui::Div> {
    let (bg, fg, border, hover, weight) = match kind {
        WBtn::Primary => (
            t.accent,
            t.accent_fg,
            t.accent,
            t.accent_hover,
            FontWeight::BOLD,
        ),
        WBtn::Regular => (
            t.card_alt_bg,
            t.fg,
            strong_border(t),
            t.active,
            FontWeight::SEMIBOLD,
        ),
        WBtn::Ghost => (
            hsla(0.0, 0.0, 0.0, 0.0),
            t.fg_secondary,
            hsla(0.0, 0.0, 0.0, 0.0),
            t.hover,
            FontWeight::SEMIBOLD,
        ),
        WBtn::Danger => (t.error_soft, t.error, t.error, t.error_soft, FontWeight::SEMIBOLD),
    };
    let height = if compact { 28.0 } else { 32.0 };
    let pad_x = if compact { 9.0 } else { 11.0 };
    let font_size = if compact { 11.5 } else { 12.0 };
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .h(px(height))
        .px(px(pad_x))
        .rounded(px(if compact { 5.0 } else { 6.0 }))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(font_size))
        .line_height(px(15.0))
        .font_weight(weight)
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(label.into())
}

fn ws_icon_btn(
    id: impl Into<SharedString>,
    icon_name: &'static str,
    t: &DesignTokens,
) -> Stateful<gpui::Div> {
    let hover = t.hover;
    div()
        .id(ElementId::Name(id.into()))
        .size(px(30.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(icon(icon_name, 15.0, t.fg_secondary))
}

fn kbd(label: &'static str, t: &DesignTokens) -> gpui::Div {
    div()
        .flex_none()
        .px(px(4.0))
        .py(px(2.0))
        .rounded(px(3.0))
        .border_1()
        .border_color(t.border)
        .bg(t.hover)
        .text_color(t.fg_secondary)
        .text_size(px(9.0))
        .line_height(px(10.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}

fn strata_mark(t: &DesignTokens) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.3))
        .w(px(17.0))
        .flex_none()
        .child(div().w(px(17.0)).h(px(3.0)).rounded(px(1.5)).bg(t.accent))
        .child(div().w(px(12.5)).h(px(3.0)).rounded(px(1.5)).bg(t.accent))
        .child(div().w(px(8.0)).h(px(3.0)).rounded(px(1.5)).bg(t.accent))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChipTone {
    Ready,
    Review,
}

fn state_chip(label: &'static str, tone: ChipTone, t: &DesignTokens) -> gpui::Div {
    let (fg, dot_bg, dot_border) = match tone {
        ChipTone::Ready => (
            t.fg_secondary,
            hsla(0.0, 0.0, 0.0, 0.0),
            t.fg_muted,
        ),
        ChipTone::Review => (t.warning, t.warning, t.warning),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .text_size(px(11.5))
        .line_height(px(15.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(
            div()
                .size(px(6.0))
                .rounded(px(999.0))
                .bg(dot_bg)
                .border_1()
                .border_color(dot_border),
        )
        .child(label)
}

fn stage_path(active: usize, complete: bool, t: &DesignTokens) -> gpui::Div {
    const LABELS: [&str; 4] = ["Ready", "In progress", "Review", "Completed"];
    let mut row = div()
        .w_full()
        .flex()
        .items_center()
        .pt(px(14.0));
    for (ix, label) in LABELS.iter().enumerate() {
        let done = complete || ix < active;
        let is_active = if complete { ix == 3 } else { ix == active };
        let (node_bg, node_border, node_fg) = if complete && ix == 3 {
            (t.success, t.success, t.accent_fg)
        } else if done {
            (t.success_soft, ok_border(t), t.success)
        } else if is_active {
            (t.accent_soft, t.accent, t.accent)
        } else {
            (
                hsla(0.0, 0.0, 0.0, 0.0),
                hairline(t, if t.is_light { 0.24 } else { 0.22 }),
                t.fg_muted,
            )
        };
        let node: AnyElement = if done || (complete && ix == 3) {
            div()
                .size(px(16.0))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(999.0))
                .bg(node_bg)
                .border_1()
                .border_color(node_border)
                .child(icon("check", 10.0, node_fg))
                .into_any_element()
        } else {
            div()
                .size(px(16.0))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(999.0))
                .bg(node_bg)
                .border_1()
                .border_color(node_border)
                .when(is_active, |d| {
                    d.child(
                        div()
                            .size(px(6.0))
                            .rounded(px(999.0))
                            .bg(t.accent),
                    )
                })
                .into_any_element()
        };
        let fg = if is_active {
            t.fg
        } else if done {
            t.fg_secondary
        } else {
            t.fg_muted
        };
        row = row.child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .text_size(px(11.5))
                .line_height(px(15.0))
                .font_weight(if is_active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(fg)
                .child(node)
                .child(*label),
        );
        if ix < LABELS.len() - 1 {
            let line_color = if done {
                gpui::hsla(t.success.h, t.success.s, t.success.l, 0.40)
            } else {
                strong_border(t)
            };
            row = row.child(
                div()
                    .flex_1()
                    .min_w(px(18.0))
                    .h(px(1.0))
                    .mx(px(8.0))
                    .bg(line_color),
            );
        }
    }
    row
}

fn diff_source_label(key: &str) -> &'static str {
    if key.starts_with("theme.") {
        "Appearance"
    } else if key.starts_with("strata.extraPackages") || key == "extraPackages" {
        "Apps"
    } else if key.starts_with("features.") {
        "Sources"
    } else if key.starts_with("persistence.") {
        "Persistence"
    } else if key.starts_with("security.")
        || key.starts_with("openssh")
        || key.starts_with("extraUsers")
        || key.starts_with("hardening")
    {
        "Security"
    } else if key.starts_with("services.") || key.starts_with("desktop.") || key.starts_with("profile") {
        "Workstation"
    } else if key.starts_with("hardware.")
        || key.starts_with("storage.")
        || key.starts_with("boot.")
        || key.starts_with("network.")
        || key.starts_with("perf")
        || key.starts_with("virtualisation")
    {
        "Hardware"
    } else {
        "Manifest"
    }
}

fn humanize_change_key(key: &str) -> String {
    match key {
        "services.xserver.desktopManager.plasma6.enable" => "KDE Plasma 6 desktop".into(),
        "strata.extraPackages" | "extraPackages" => "Declared applications".into(),
        "features.flatpak" => "Flatpak and Flathub".into(),
        "theme.palette" => "Design palette".into(),
        "profile" => "Hardware profile".into(),
        "persistence.preset" => "Persistence preset".into(),
        "hardware.kernel" => "Kernel track".into(),
        other => other.to_string(),
    }
}

fn truncate_value(v: &str, max: usize) -> String {
    let trimmed = v.trim();
    if trimmed.chars().count() <= max {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn next_generation_label(current: &str) -> String {
    let parsed = generation_label(current)
        .trim()
        .trim_start_matches("system-")
        .trim_end_matches("-link")
        .parse::<u64>()
        .ok();
    match parsed {
        Some(n) => format!("Generation {}", n + 1),
        None => "the next generation".into(),
    }
}

fn current_generation_number(current: &str) -> Option<u64> {
    generation_label(current)
        .trim()
        .trim_start_matches("system-")
        .trim_end_matches("-link")
        .parse::<u64>()
        .ok()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompletionKind {
    Applied,
    StagedForBoot,
    RolledBack,
}

#[derive(Clone)]
pub struct CompletionSummary {
    kind: CompletionKind,
    generation_number: Option<u64>,
    applied: Vec<DiffChange>,
    snapshot_count: usize,
    manifest_valid: bool,
    pending_after: Option<PendingState>,
    further_action: Option<String>,
}

pub(super) fn is_completion_worker(title: &str) -> bool {
    title.starts_with("Switching running NixOS configuration")
        || title.starts_with("Setting next-boot NixOS configuration")
        || title.starts_with("Running nixos-rebuild")
        || title.starts_with("Rolling back system generation")
}

pub(super) fn record_completion(
    app: &mut StrataApp,
    worker_title: &str,
    applied: Vec<DiffChange>,
    cx: &mut Context<StrataApp>,
) {
    let (generation, pending_after) = app
        .cached_shell
        .as_ref()
        .map(|s| {
            let gen = current_generation_number(&s.status.current_generation);
            let pending = s.diff.as_ref().ok().map(|d| d.pending_state);
            (gen, pending)
        })
        .unwrap_or((None, None));
    let (snapshot_count, manifest_valid) = app
        .cached_shell
        .as_ref()
        .map(|s| (s.status.snapshot_count, s.status.manifest_valid))
        .unwrap_or((0, true));
    let boot_only = worker_title.starts_with("Setting next-boot");
    let rollback = worker_title.starts_with("Rolling back");
    let kind = if rollback {
        CompletionKind::RolledBack
    } else if boot_only || pending_after == Some(PendingState::RebootRequired) {
        CompletionKind::StagedForBoot
    } else {
        CompletionKind::Applied
    };
    let applied = if kind == CompletionKind::RolledBack {
        Vec::new()
    } else {
        applied
    };
    let further_action = match kind {
        CompletionKind::StagedForBoot => Some("Restart to finish".into()),
        CompletionKind::RolledBack => match pending_after {
            Some(PendingState::RebootRequired) => Some("Restart to finish".into()),
            Some(PendingState::RebuildNeeded) => {
                Some("Saved configuration still needs to be applied".into())
            }
            _ => None,
        },
        CompletionKind::Applied => match pending_after {
            Some(PendingState::RebootRequired) => Some("Restart to finish".into()),
            Some(PendingState::RebuildNeeded) => Some("Further changes are waiting".into()),
            _ => None,
        },
    };
    app.completion_summary = Some(CompletionSummary {
        kind,
        generation_number: generation,
        applied,
        snapshot_count,
        manifest_valid,
        pending_after,
        further_action,
    });
    app.active_page = "overview".into();
    app.tasks_open = false;
    app.cart_open = false;
    app.menu_open = false;
    cx.notify();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::state::NAV_ITEMS;

    #[test]
    fn task_catalog_covers_every_workspace_page() {
        let pages: Vec<_> = NAV_ITEMS.iter().filter(|item| item.id != "overview").collect();
        assert_eq!(TASKS.len(), pages.len());
        for item in pages {
            assert!(
                TASKS.iter().any(|task| task.id == item.id),
                "missing task for {}",
                item.id
            );
        }
        for id in UP_NEXT.iter().chain(COMPLETION_UP_NEXT.iter()) {
            assert!(task_spec(id).is_some(), "missing task {id}");
        }
        for group in TASK_GROUPS {
            assert!(TASKS.iter().any(|task| task.group == *group));
        }
    }

    #[test]
    fn cart_source_and_key_labels_are_stable() {
        assert_eq!(diff_source_label("theme.palette"), "Appearance");
        assert_eq!(diff_source_label("extraPackages"), "Apps");
        assert_eq!(diff_source_label("features.flatpak"), "Sources");
        assert_eq!(diff_source_label("persistence.preset"), "Persistence");
        assert_eq!(humanize_change_key("theme.palette"), "Design palette");
        assert_eq!(next_generation_label("system-14-link"), "Generation 15");
    }
}

impl StrataApp {
    pub(super) fn pending_diff_changes(&self) -> Vec<DiffChange> {
        if let Some(snap) = &self.cached_shell {
            if let Ok(diff) = &snap.diff {
                return diff.changes.clone();
            }
        }
        get_manifest_diff(&self.cfg)
            .map(|d| d.changes)
            .unwrap_or_default()
    }

    fn overview_status(&self) -> (crate::lifecycle::SystemStatusReport, Result<crate::lifecycle::ManifestDiffReport, String>) {
        if let Some(snap) = &self.cached_shell {
            (snap.status.clone(), snap.diff.clone())
        } else {
            (
                get_system_status(&self.cfg),
                get_manifest_diff(&self.cfg),
            )
        }
    }

    pub(super) fn render_workspace_topbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let (status, _) = self.overview_status();
        let gen_label = if status.current_generation == "unavailable" || status.current_generation.is_empty() {
            "unavailable".into()
        } else {
            generation_label(&status.current_generation).to_string()
        };
        let device_meta = format!(
            "{} {} · Generation {}",
            status.distro, status.version, gen_label
        );

        let brand = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .items_center()
            .gap(px(9.0))
            .child(strata_mark(&t))
            .child(
                div()
                    .flex_none()
                    .text_size(px(13.0))
                    .line_height(px(16.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.fg)
                    .child("Control Center"),
            )
            .child(div().w(px(1.0)).h(px(12.0)).flex_none().bg(strong_border(&t)))
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.5))
                    .line_height(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.fg_secondary)
                    .child(status.hostname.clone()),
            )
            .child(
                div()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(11.5))
                    .line_height(px(15.0))
                    .text_color(t.fg_muted)
                    .child(device_meta),
            );

        let search = div()
            .id("hdr-search")
            .w(px(128.0))
            .h(px(30.0))
            .mr(px(4.0))
            .px(px(9.0))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(t.border)
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover))
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_command_palette(window, cx);
            }))
            .child(icon("search", 13.0, t.fg_muted))
            .child(
                div()
                    .flex_1()
                    .text_size(px(11.5))
                    .text_color(t.fg_muted)
                    .child("Search"),
            )
            .child(kbd("Ctrl K", &t));

        let refresh = ws_icon_btn("hdr-refresh", "refresh", &t).on_click(cx.listener(
            |this, _, _, cx| {
                this.mark_all_dirty();
                this.refresh_shell_snapshot(cx);
                let p = this.active_page.clone();
                this.refresh_page_state(&p, true, cx);
                this.set_status(true, "System information refreshed.", cx);
            },
        ));
        let activity = ws_icon_btn("hdr-activity", "activity", &t).on_click(
            cx.listener(|this, _, _, cx| this.toggle_console(cx)),
        );
        let more = ws_icon_btn("hdr-more", "more", &t).on_click(cx.listener(
            |this, _, _, cx| {
                this.menu_open = !this.menu_open;
                cx.notify();
            },
        ));

        div()
            .w_full()
            .h(px(52.0))
            .flex_none()
            .flex()
            .justify_center()
            .px(px(16.0))
            .child(
                div()
                    .w_full()
                    .max_w(px(860.0))
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(brand)
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(2.0))
                            .child(search)
                            .child(refresh)
                            .child(activity)
                            .child(more),
                    ),
            )
            .into_any_element()
    }

    fn render_error_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, msg) = self.status_banner.as_ref().filter(|(ok, _)| !*ok)?;
        let t = self.tokens;
        Some(
            div()
                .w_full()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(12.0))
                .py(px(9.0))
                .rounded(px(9.0))
                .border_1()
                .border_color(warn_border(&t))
                .bg(t.warning_soft)
                .child(icon("alert", 14.0, t.warning))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(t.fg)
                        .child(msg.clone()),
                )
                .when(self.build_log.failure.as_ref() == Some(msg), |d| {
                    d.child(ws_btn("show-build-log", "View build log", WBtn::Regular, true, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_console(cx);
                            this.build_log.visible = true;
                            this.build_log.copied = false;
                        })))
                })
                .child(
                    div()
                        .id("dismiss-error")
                        .size(px(24.0))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(999.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.status_banner = None;
                            cx.notify();
                        }))
                        .child(icon("x", 13.0, t.fg_secondary)),
                )
                .into_any_element(),
        )
    }

    fn render_state_board(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let (status, diff_res) = self.overview_status();
        let pending = match &diff_res {
            Ok(diff) => diff.pending_state,
            Err(_) => PendingState::NoBaseline,
        };
        let change_count = match &diff_res {
            Ok(diff) => diff.changes.len(),
            Err(_) => 0,
        };
        let next_gen = next_generation_label(&status.current_generation);
        let diag_warn = self.diag.report.as_ref().map(|r| r.warn_count).unwrap_or(0);
        let diag_fail = self.diag.report.as_ref().map(|r| r.fail_count).unwrap_or(0);

        let (_kicker, title, sub, primary_label, target, next_titles, next_subs): (
            &'static str,
            String,
            String,
            &'static str,
            &'static str,
            [String; 3],
            [String; 3],
        ) = match pending {
            PendingState::NoBaseline => (
                "READY",
                "Set up your first build".into(),
                if status.manifest_exists {
                    "No previous build yet. Build a starting point from manifest.json.".into()
                } else {
                    "No configuration yet. Create a manifest to start your first build.".into()
                },
                "Start task",
                "lifecycle",
                [
                    "Build preview".into(),
                    "Review changes".into(),
                    "First build active".into(),
                ],
                [
                    "Build the first generation and inspect its closure diff.".into(),
                    "Check the diff, then build and switch together.".into(),
                    "Switched, verified, and recorded in Versions.".into(),
                ],
            ),
            PendingState::RebuildNeeded => (
                "READY",
                "Update and switch".into(),
                format!(
                    "{} staged change{} ready to build. Preview, then switch.",
                    change_count.max(1),
                    if change_count.max(1) == 1 { "" } else { "s" }
                ),
                "Start task",
                "lifecycle",
                [
                    "Build preview".into(),
                    "Review changes".into(),
                    format!("{next_gen} active"),
                ],
                [
                    format!("Build {next_gen} and inspect the closure diff."),
                    format!(
                        "Check the diff and apply {} staged change{} together.",
                        change_count.max(1),
                        if change_count.max(1) == 1 { "" } else { "s" }
                    ),
                    "Switched, verified, and recorded in Versions.".into(),
                ],
            ),
            PendingState::RebootRequired => (
                "READY",
                "Restart to finish".into(),
                "A new generation is staged for next boot. Review Versions before restarting."
                    .into(),
                "Start task",
                "lifecycle",
                [
                    "Review versions".into(),
                    "Restart".into(),
                    "Completed".into(),
                ],
                [
                    "Inspect staged generations and rollback options.".into(),
                    "Restart or switch the running session from Updates.".into(),
                    "Running the staged generation after restart.".into(),
                ],
            ),
            PendingState::Synced => (
                "READY",
                "Check device health".into(),
                if diag_fail > 0 {
                    format!(
                        "System matches manifest.json. {} failure{} need attention.",
                        diag_fail,
                        if diag_fail == 1 { "" } else { "s" }
                    )
                } else if diag_warn > 0 {
                    format!(
                        "System matches manifest.json. Review {} advisory warning{}.",
                        diag_warn,
                        if diag_warn == 1 { "" } else { "s" }
                    )
                } else {
                    "System matches manifest.json. Run a health check to confirm everything is ready.".into()
                },
                "Start task",
                "diagnostics",
                [
                    "Run checks".into(),
                    "Review findings".into(),
                    "Healthy system".into(),
                ],
                [
                    "Verify boot, storage, services, and configuration.".into(),
                    "Resolve failures or advisory warnings.".into(),
                    "Verified and recorded in this session.".into(),
                ],
            ),
        };

        let accent = t.accent;
        let head = |label: &'static str, active: bool| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(9.5))
                .line_height(px(12.0))
                .font_weight(FontWeight::BOLD)
                .text_color(if active { accent } else { t.fg_muted })
                .child(
                    div()
                        .size(px(6.0))
                        .rounded(px(999.0))
                        .when(active, |d| d.bg(accent))
                        .when(!active, |d| {
                            d.border_1().border_color(t.fg_muted)
                        }),
                )
                .child(label)
        };

        let snapshot_count = status.snapshot_count;
        let snapshot_rec = snapshot_count == 0;
        let active_note: AnyElement = if snapshot_rec {
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .text_color(t.fg_muted)
                        .child(icon("alert", 12.0, t.warning))
                        .child("Snapshot recommended"),
                )
                .child(
                    div()
                        .id("board-create-snapshot")
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .line_height(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.fg_secondary)
                        .hover(move |s| s.text_color(t.accent))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let cfg = this.cfg.clone();
                            this.active_page = "overview".into();
                            this.run_action(
                                "Creating read-only Btrfs snapshot...",
                                None,
                                true,
                                move || create_snapshot(&cfg, "pre-change"),
                                cx,
                            );
                        }))
                        .child("Create snapshot"),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .text_size(px(11.0))
                .line_height(px(15.0))
                .text_color(t.fg_muted)
                .child(icon("check-circle", 12.0, t.success))
                .child(format!(
                    "{} restore point{} available",
                    snapshot_count,
                    if snapshot_count == 1 { "" } else { "s" }
                ))
                .into_any_element()
        };

        let target_cell = target;
        let primary_btn = ws_btn("board-primary", primary_label, WBtn::Primary, true, &t)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.switch_to_page(target_cell, cx);
            }));

        let active_col = div()
            .w(px(254.0))
            .flex_none()
            .min_w(px(0.0))
            .min_h(px(164.0))
            .flex()
            .flex_col()
            .gap(px(5.0))
            .p(px(14.0))
            .bg(t.accent_softer)
            .border_r_1()
            .border_color(t.border)
            .child(head("READY", true))
            .child(
                div()
                    .mt(px(4.0))
                    .text_size(px(15.0))
                    .line_height(px(20.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.fg)
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .text_color(t.fg_muted)
                    .child(sub.clone()),
            )
            .child(active_note)
            .child(div().flex_1())
            .child(div().flex().child(primary_btn));

        let future_col = |idx: usize, head_label: &'static str| {
            let title = next_titles[idx].clone();
            let sub = next_subs[idx].clone();
            div()
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(164.0))
                .flex()
                .flex_col()
                .gap(px(5.0))
                .p(px(14.0))
                .when(idx < 2, |d| d.border_r_1().border_color(t.border))
                .child(head(head_label, false))
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(12.5))
                        .line_height(px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.fg_secondary)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .line_height(px(16.0))
                        .text_color(t.fg_muted)
                        .child(sub),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.fg_muted)
                        .child(
                            div()
                                .size(px(6.0))
                                .rounded(px(999.0))
                                .border_1()
                                .border_color(t.fg_muted),
                        )
                        .child("Waiting"),
                )
        };

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .rounded(px(10.0))
            .border_1()
            .border_color(hairline(&t, if t.is_light { 0.12 } else { 0.10 }))
            .bg(soft_bg(&t))
            .overflow_hidden()
            .child(active_col)
            .child(future_col(0, "IN PROGRESS"))
            .child(future_col(1, "REVIEW"))
            .child(future_col(2, "COMPLETED"))
            .into_any_element()
    }

    fn task_row(
        &self,
        id: &'static str,
        ix: usize,
        total: usize,
        t: &DesignTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let spec = task_spec(id).unwrap_or(&TASKS[0]);
        let is_review = id == "diagnostics"
            && self
                .diag
                .report
                .as_ref()
                .map(|r| r.warn_count > 0 || r.fail_count > 0)
                .unwrap_or(false);
        let icon_color = if is_review { t.warning } else { t.fg_muted };
        let chip = if is_review {
            state_chip("Review", ChipTone::Review, t)
        } else {
            state_chip("Ready", ChipTone::Ready, t)
        };
        let sub = if id == "diagnostics" {
            match &self.diag.report {
                Some(r) => {
                    let plural = |n: usize| if n == 1 { "" } else { "s" };
                    if r.fail_count > 0 {
                        format!(
                            "{} check{} passed · {} failure{} · {} advisory warning{}",
                            r.ok_count,
                            plural(r.ok_count),
                            r.fail_count,
                            plural(r.fail_count),
                            r.warn_count,
                            plural(r.warn_count)
                        )
                    } else {
                        format!(
                            "{} check{} passed · {} advisory warning{}",
                            r.ok_count,
                            plural(r.ok_count),
                            r.warn_count,
                            plural(r.warn_count)
                        )
                    }
                }
                None => spec.sub.to_string(),
            }
        } else {
            spec.sub.to_string()
        };
        let row_id = format!("task-row-{id}");
        div()
            .id(ElementId::Name(SharedString::from(row_id)))
            .min_h(px(52.0))
            .flex()
            .items_center()
            .gap(px(11.0))
            .px(px(15.0))
            .when(ix + 1 < total, |d| d.border_b_1().border_color(t.border))
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.switch_to_page(id, cx);
            }))
            .child(icon(spec.icon_name, 16.0, icon_color))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .line_height(px(16.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.fg)
                            .child(spec.title),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(12.0))
                            .line_height(px(15.0))
                            .text_color(t.fg_muted)
                            .child(sub),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .child(chip)
                    .child(icon("chevron-right", 15.0, t.fg_muted)),
            )
            .into_any_element()
    }

    fn render_up_next(&self, ids: &[&'static str], t: &DesignTokens, cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        for (ix, id) in ids.iter().enumerate() {
            rows.push(self.task_row(id, ix, ids.len(), t, cx));
        }
        let all_click = div()
            .id("all-tasks")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(3.0))
            .cursor_pointer()
            .text_size(px(11.5))
            .line_height(px(15.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(t.fg_secondary)
            .hover(move |s| s.text_color(t.fg))
            .on_click(cx.listener(|this, _, _, cx| {
                this.tasks_open = true;
                this.cart_open = false;
                cx.notify();
            }))
            .child("All tasks")
            .child(icon("chevron-right", 13.0, t.fg_muted));

        div()
            .w_full()
            .min_w(px(0.0))
            .mt(px(20.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb(px(8.0))
                    .px(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .line_height(px(17.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.fg)
                            .child("Up next"),
                    )
                    .child(all_click),
            )
            .child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(hairline(t, 0.09))
                    .bg(soft_bg(t))
                    .overflow_hidden()
                    .children(rows),
            )
            .into_any_element()
    }

    fn cart_model(&self, completed: bool) -> (usize, &'static str, String, Option<&'static str>, Option<(&'static str, &'static str)>) {
        let t = self.tokens;
        let _ = t;
        if completed {
            return (
                0,
                "check-circle",
                "No staged changes · All changes applied · Session saved".into(),
                None,
                Some(("All applied", "ok")),
            );
        }
        let (status, diff_res) = self.overview_status();
        let snapshot_count = status.snapshot_count;
        match diff_res {
            Ok(diff) => match diff.pending_state {
                PendingState::Synced => (
                    0,
                    "check-circle",
                    "No staged changes · System matches manifest.json".into(),
                    None,
                    Some(("All applied", "ok")),
                ),
                PendingState::NoBaseline => (
                    0,
                    "archive",
                    if status.manifest_exists {
                        "No staged changes yet · First build ready".into()
                    } else {
                        "No staged changes yet · Create a manifest to begin".into()
                    },
                    Some("Review changes"),
                    None,
                ),
                PendingState::RebootRequired => {
                    let n = diff.changes.len();
                    let sub = if n > 0 {
                        format!(
                            "{} staged change{} · Built for next boot · Restart to finish",
                            n,
                            if n == 1 { "" } else { "s" }
                        )
                    } else {
                        "Changes are built for next boot · Restart to finish".into()
                    };
                    (
                        n,
                        "archive",
                        sub,
                        Some("Review changes"),
                        None,
                    )
                }
                PendingState::RebuildNeeded => {
                    let n = diff.changes.len();
                    let validation = if status.manifest_valid {
                        "Validation passed"
                    } else {
                        "Manifest needs attention"
                    };
                    let mut sub = format!(
                        "{} staged change{} · {}",
                        n,
                        if n == 1 { "" } else { "s" },
                        validation
                    );
                    if snapshot_count == 0 {
                        sub.push_str(" · 1 recommendation");
                    }
                    (n, "archive", sub, Some("Review changes"), None)
                }
            },
            Err(_) => (
                0,
                "alert",
                "Baseline unavailable · Open Updates to compare and rebuild".into(),
                Some("Review changes"),
                None,
            ),
        }
    }

    fn render_cart_dock(&self, completed: bool, t: &DesignTokens, cx: &mut Context<Self>) -> AnyElement {
        let (count, icon_name, sub, review_label, done_stat) = self.cart_model(completed);
        let (icon_fg, icon_bg, icon_border) = if done_stat.is_some() {
            (t.success, t.success_soft, ok_border(t))
        } else if icon_name == "alert" {
            (t.error, t.error_soft, warn_border(t))
        } else {
            (t.accent, t.accent_soft, gpui::hsla(t.accent.h, t.accent.s, t.accent.l, 0.36))
        };
        let mut right = div().flex().flex_none().items_center().gap(px(8.0));
        if let Some((label, _tone)) = done_stat {
            right = right.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.success)
                    .child(icon("check-circle", 13.0, t.success))
                    .child(label),
            );
        } else {
            right = right.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_size(px(11.5))
                    .text_color(t.fg_muted)
                    .child(icon("check", 12.0, t.success))
                    .child("Session saved"),
            );
            if let Some(label) = review_label {
                right = right.child(
                    ws_btn("cart-review", label, WBtn::Regular, true, t)
                        .gap(px(4.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cart_open = true;
                            this.tasks_open = false;
                            this.menu_open = false;
                            cx.notify();
                        }))
                        .child(icon("chevron-right", 13.0, t.fg_muted)),
                );
            }
        }
        let title = if count > 0 {
            div()
                .flex()
                .items_center()
                .gap(px(7.0))
                .text_size(px(12.5))
                .line_height(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.fg)
                .child("Change cart")
                .child(
                    div()
                        .h(px(17.0))
                        .min_w(px(17.0))
                        .px(px(4.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .bg(t.accent_soft)
                        .text_color(t.accent)
                        .text_size(px(10.0))
                        .line_height(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .child(format!("{count}")),
                )
        } else {
            div()
                .text_size(px(12.5))
                .line_height(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.fg)
                .child("Change cart")
        };

        div()
            .w_full()
            .min_h(px(54.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .pl(px(12.0))
            .pr(px(10.0))
            .py(px(6.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(strong_border(t))
            .bg(soft_bg(t))
            .child(
                div()
                    .size(px(28.0))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(icon_border)
                    .bg(icon_bg)
                    .child(icon(icon_name, 15.0, icon_fg)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(title)
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(11.5))
                            .line_height(px(15.0))
                            .text_color(t.fg_muted)
                            .child(sub),
                    ),
            )
            .child(right)
            .into_any_element()
    }

    fn render_completion_workspace(
        &self,
        summary: &CompletionSummary,
        viewport_h: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let kind = summary.kind;
        let gen = summary.generation_number;
        let count = summary.applied.len();
        let plural = if count == 1 { "" } else { "s" };
        let matches_running = summary.pending_after == Some(PendingState::Synced);

        let (eyebrow, title, lead): (String, String, String) = match kind {
            CompletionKind::Applied => {
                let eyebrow = match gen {
                    Some(n) => format!("Completed · Generation {n} is active"),
                    None => "Completed · Your changes are active".into(),
                };
                let title = match gen {
                    Some(n) => format!("You're running generation {n}"),
                    None => "You're running the updated system".into(),
                };
                let lead = if count > 0 {
                    format!(
                        "{} staged change{} {} validated, built, and switched together.{}",
                        count,
                        plural,
                        if count == 1 { "was" } else { "were" },
                        if matches_running {
                            " Your saved configuration now matches the running system."
                        } else {
                            " Further saved changes are still waiting to be applied."
                        }
                    )
                } else if matches_running {
                    "Your saved configuration was validated, built, and switched. It now matches the running system.".into()
                } else {
                    "Your saved configuration was validated, built, and switched. Further saved changes are still waiting to be applied.".into()
                };
                (eyebrow, title, lead)
            }
            CompletionKind::StagedForBoot => {
                let eyebrow = match gen {
                    Some(n) => format!("Staged · Generation {n} is ready for next boot"),
                    None => "Staged · Changes are ready for next boot".into(),
                };
                let title = match gen {
                    Some(n) => format!("Generation {n} is ready for restart"),
                    None => "Changes are ready for restart".into(),
                };
                let lead = if count > 0 {
                    format!(
                        "{} staged change{} {} validated and built for the next boot. Restart to activate {}.",
                        count,
                        plural,
                        if count == 1 { "was" } else { "were" },
                        if count == 1 { "it" } else { "them" }
                    )
                } else {
                    "Your saved configuration was validated and built for the next boot. Restart to activate it.".into()
                };
                (eyebrow, title, lead)
            }
            CompletionKind::RolledBack => {
                let eyebrow = match gen {
                    Some(n) => format!("Complete · Rolled back to generation {n}"),
                    None => "Complete · System generation rolled back".into(),
                };
                let title = match gen {
                    Some(n) => format!("You're running generation {n}"),
                    None => "System generation rolled back".into(),
                };
                let lead = match summary.pending_after {
                    Some(PendingState::RebuildNeeded) => "The running system was rolled back. Your saved configuration has changes that are not part of this generation.".into(),
                    Some(PendingState::RebootRequired) => "The running system was rolled back. A different generation is staged for the next boot.".into(),
                    _ => "The running system was rolled back to the selected generation.".into(),
                };
                (eyebrow, title, lead)
            }
        };

        let mut change_rows: Vec<AnyElement> = Vec::new();
        if kind == CompletionKind::RolledBack {
            change_rows.push(
                div()
                    .min_h(px(32.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .px(px(24.0))
                    .border_t_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .w(px(92.0))
                            .flex_none()
                            .text_size(px(11.5))
                            .text_color(t.fg_muted)
                            .child("System"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.fg_secondary)
                            .child("Running an earlier system generation"),
                    )
                    .into_any_element(),
            );
        } else if summary.applied.is_empty() {
            let detail = match kind {
                CompletionKind::StagedForBoot => "Configuration built for next boot",
                _ => "Configuration built and switched",
            };
            change_rows.push(
                div()
                    .min_h(px(32.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .px(px(24.0))
                    .border_t_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .w(px(92.0))
                            .flex_none()
                            .text_size(px(11.5))
                            .text_color(t.fg_muted)
                            .child("System"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.fg_secondary)
                            .child(detail),
                    )
                    .into_any_element(),
            );
        } else {
            for change in summary.applied.iter().take(6) {
                change_rows.push(
                    div()
                        .min_h(px(32.0))
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .px(px(24.0))
                        .border_t_1()
                        .border_color(hairline(&t, 0.055))
                        .child(
                            div()
                                .w(px(92.0))
                                .flex_none()
                                .text_size(px(11.5))
                                .text_color(t.fg_muted)
                                .child(diff_source_label(&change.key)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.fg_secondary)
                                .child(humanize_change_key(&change.key)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_family("JetBrains Mono")
                                .text_size(px(11.0))
                                .text_color(t.fg_muted)
                                .child(change.key.clone()),
                        )
                        .into_any_element(),
                );
            }
        }

        let done_btn = ws_btn("completion-done", "Done", WBtn::Primary, false, &t).on_click(
            cx.listener(|this, _, _, cx| {
                this.completion_summary = None;
                cx.notify();
            }),
        );
        let diag_btn = ws_btn("completion-diag", "Run diagnostics", WBtn::Ghost, false, &t)
            .on_click(cx.listener(|this, _, _, cx| {
                this.completion_summary = None;
                this.switch_to_page("diagnostics", cx);
            }));

        let check_item = |icon_name: &'static str, color: Hsla, text: String| -> AnyElement {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.fg_secondary)
                .child(icon(icon_name, 13.0, color))
                .child(text)
                .into_any_element()
        };
        let mut check_items: Vec<AnyElement> = Vec::new();
        match kind {
            CompletionKind::Applied => {
                let msg = if summary.applied.is_empty() {
                    "Configuration applied".to_string()
                } else {
                    format!("{} change{} applied", count, plural)
                };
                check_items.push(check_item("check-circle", t.success, msg));
            }
            CompletionKind::StagedForBoot => {
                let msg = if summary.applied.is_empty() {
                    "Configuration built for next boot".to_string()
                } else {
                    format!("{} change{} built for next boot", count, plural)
                };
                check_items.push(check_item("check-circle", t.success, msg));
            }
            CompletionKind::RolledBack => {
                check_items.push(check_item(
                    "check-circle",
                    t.success,
                    "Rollback complete".to_string(),
                ));
            }
        }
        if summary.manifest_valid {
            check_items.push(check_item(
                "check-circle",
                t.success,
                if kind == CompletionKind::RolledBack {
                    "Saved configuration valid".to_string()
                } else {
                    "Validation passed".to_string()
                },
            ));
        } else {
            check_items.push(check_item(
                "alert",
                t.warning,
                "Manifest review needed".to_string(),
            ));
        }
        if summary.snapshot_count > 0 {
            check_items.push(check_item(
                "check-circle",
                t.success,
                format!(
                    "{} snapshot{} available",
                    summary.snapshot_count,
                    if summary.snapshot_count == 1 { "" } else { "s" }
                ),
            ));
        }
        let right_check: AnyElement = match &summary.further_action {
            Some(action) => div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.warning)
                .child(icon("alert", 13.0, t.warning))
                .child(action.clone())
                .into_any_element(),
            None => div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.success)
                .child(icon("check-circle", 13.0, t.success))
                .child("No further action required")
                .into_any_element(),
        };

        let (status_color, card_border) = if kind == CompletionKind::Applied {
            (t.success, ok_border(&t))
        } else {
            (
                t.accent,
                gpui::hsla(t.accent.h, t.accent.s, t.accent.l, 0.34),
            )
        };
        let stage_el = match kind {
            CompletionKind::Applied => Some(stage_path(0, true, &t)),
            CompletionKind::StagedForBoot => Some(stage_path(3, false, &t)),
            CompletionKind::RolledBack => None,
        };
        let changes_heading = match kind {
            CompletionKind::Applied => "WHAT CHANGED",
            CompletionKind::StagedForBoot => "WHAT WILL CHANGE",
            CompletionKind::RolledBack => "ROLLBACK SUMMARY",
        };
        let changes_meta = match kind {
            CompletionKind::Applied => match gen {
                Some(n) => format!("Generation {} → {}", n.saturating_sub(1), n),
                None => "Applied configuration".into(),
            },
            CompletionKind::StagedForBoot => match gen {
                Some(n) => format!("Next boot: Generation {n}"),
                None => "Staged for next boot".into(),
            },
            CompletionKind::RolledBack => match gen {
                Some(n) => format!("Now running Generation {n}"),
                None => "Rolled back".into(),
            },
        };

        let focus = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .rounded(px(12.0))
            .border_1()
            .border_color(card_border)
            .bg(t.card_bg)
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(20.0))
                    .px(px(24.0))
                    .pt(px(20.0))
                    .pb(px(16.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.0))
                                    .mb(px(8.0))
                                    .text_size(px(10.5))
                                    .line_height(px(14.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(status_color)
                                    .child(
                                        div()
                                            .size(px(6.0))
                                            .rounded(px(999.0))
                                            .bg(status_color),
                                    )
                                    .child(eyebrow.to_uppercase()),
                            )
                            .child(
                                div()
                                    .text_size(px(24.0))
                                    .line_height(px(30.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.fg)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .mt(px(6.0))
                                    .text_size(px(13.0))
                                    .line_height(px(20.0))
                                    .text_color(t.fg_secondary)
                                    .child(lead),
                            )
                            .when_some(stage_el, |d, stage| d.child(stage)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(4.0))
                            .child(diag_btn)
                            .child(done_btn),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .border_t_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .h(px(30.0))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .px(px(24.0))
                            .text_size(px(9.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.fg_muted)
                            .child(changes_heading)
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.fg_muted)
                                    .child(changes_meta),
                            ),
                    )
                    .children(change_rows),
            )
            .child(
                div()
                    .min_h(px(42.0))
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(6.0))
                    .gap_x(px(18.0))
                    .px(px(24.0))
                    .py(px(6.0))
                    .border_t_1()
                    .border_color(t.border)
                    .children(check_items)
                    .child(div().flex_1())
                    .child(right_check),
            );

        let content = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .pb(px(20.0))
            .child(focus)
            .child(self.render_up_next(COMPLETION_UP_NEXT, &t, cx))
            .child(div().flex_1())
            .child(self.render_cart_dock(kind == CompletionKind::Applied, &t, cx));

        div()
            .w_full()
            .flex()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(860.0))
                    .min_w(px(0.0))
                    .min_h(px(viewport_h.max(480.0)))
                    .px(px(16.0))
                    .pt(px(16.0))
                    .flex()
                    .flex_col()
                    .when_some(self.render_error_banner(cx), |d, banner| d.child(banner))
                    .child(content),
            )
            .into_any_element()
    }

    pub(super) fn render_workspace_overview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let viewport_h = f32::from(window.viewport_size().height) - 52.0 - 36.0;
        if let Some(summary) = self.completion_summary.clone() {
            return self.render_completion_workspace(&summary, viewport_h, cx);
        }
        let board = self.render_state_board(cx);
        let up_next = self.render_up_next(UP_NEXT, &t, cx);
        let dock = self.render_cart_dock(false, &t, cx);
        let error_banner = self.render_error_banner(cx);

        div()
            .id("page-overview")
            .w_full()
            .flex()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(860.0))
                    .min_w(px(0.0))
                    .min_h(px(viewport_h.max(480.0)))
                    .px(px(16.0))
                    .pt(px(16.0))
                    .pb(px(20.0))
                    .flex()
                    .flex_col()
                    .when_some(error_banner, |d, banner| d.child(banner).child(div().h(px(10.0))))
                    .child(board)
                    .child(up_next)
                    .child(div().flex_1())
                    .child(div().h(px(16.0)))
                    .child(dock),
            )
            .into_any_element()
    }

    fn render_overlay_header(
        &self,
        title: &str,
        meta: &str,
        close_id: &'static str,
        on_close: impl Fn(&mut Self, &mut Context<Self>) + 'static + Copy,
        t: &DesignTokens,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        div()
            .h(px(54.0))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.0))
            .pl(px(20.0))
            .pr(px(12.0))
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .flex_none()
                    .text_size(px(14.5))
                    .line_height(px(19.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.fg)
                    .child(title.to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .text_color(t.fg_muted)
                    .child(meta.to_string()),
            )
            .child(kbd("Esc", t))
            .child(
                ws_icon_btn(close_id, "x", t).on_click(cx.listener(move |this, _, _, cx| {
                    on_close(this, cx);
                })),
            )
    }

    fn render_layer_shell(
        &self,
        backdrop_id: &'static str,
        layer_id: &'static str,
        dismiss: LayerDismiss,
        fixed_height: bool,
        header: gpui::Div,
        body: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let backdrop_alpha = if t.is_light { 0.35 } else { 0.62 };
        div()
            .id(backdrop_id)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .when(fixed_height, |d| d.items_start().pt(px(30.0)))
            .bg(hsla(0.0, 0.0, 0.0, backdrop_alpha))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    if this.active_modal.is_some() {
                        return;
                    }
                    match dismiss {
                        LayerDismiss::Tool => this.switch_to_page("overview", cx),
                        LayerDismiss::Tasks => {
                            this.tasks_open = false;
                            this.task_query.update(cx, |input, cx| input.clear(cx));
                            cx.notify();
                        }
                        LayerDismiss::Cart => {
                            this.cart_open = false;
                            cx.notify();
                        }
                    }
                }),
            )
            .child(
                div()
                    .id(layer_id)
                    .w(px(920.0))
                    .max_w(gpui::relative(1.0))
                    .max_h(gpui::relative(1.0))
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .rounded(px(12.0))
                    .bg(t.window_bg)
                    .border_1()
                    .border_color(strong_border(&t))
                    .shadow_lg()
                    .overflow_hidden()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| cx.stop_propagation()),
                    )
                    .child(header)
                    .child(body),
            )
            .into_any_element()
    }

    pub(super) fn render_task_catalog_overlay(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let query = self
            .task_query
            .read(cx)
            .text()
            .trim()
            .to_ascii_lowercase();
        let header = self.render_overlay_header(
            "All tasks",
            "Choose what you want to accomplish",
            "tasks-close",
            |this, cx| {
                this.tasks_open = false;
                this.task_query.update(cx, |input, cx| input.clear(cx));
                cx.notify();
            },
            &t,
            cx,
        );

        let mut has_rows = false;
        let mut list = div().w_full().min_w(px(0.0)).flex().flex_col();
        for group in TASK_GROUPS {
            let specs: Vec<&TaskSpec> = TASKS
                .iter()
                .filter(|spec| {
                    spec.group == *group
                        && (query.is_empty()
                            || spec.title.to_ascii_lowercase().contains(&query)
                            || spec.sub.to_ascii_lowercase().contains(&query)
                            || spec.keywords.contains(&query)
                            || group.to_ascii_lowercase().contains(&query))
                })
                .collect();
            if specs.is_empty() {
                continue;
            }
            has_rows = true;
            list = list.child(
                div()
                    .px(px(20.0))
                    .pt(px(12.0))
                    .pb(px(6.0))
                    .text_size(px(9.5))
                    .line_height(px(12.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.fg_muted)
                    .child(group.to_uppercase()),
            );
            for spec in specs {
                let review = spec.id == "diagnostics"
                    && self
                        .diag
                        .report
                        .as_ref()
                        .map(|r| r.warn_count > 0 || r.fail_count > 0)
                        .unwrap_or(false);
                let icon_color = if review { t.warning } else { t.fg_muted };
                let row_id = format!("task-cat-{}", spec.id);
                let target = spec.id;
                let row = div()
                    .id(ElementId::Name(SharedString::from(row_id)))
                    .min_h(px(46.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(20.0))
                    .py(px(5.0))
                    .border_t_1()
                    .border_color(t.border)
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tasks_open = false;
                        this.switch_to_page(target, cx);
                    }))
                    .child(icon(spec.icon_name, 16.0, icon_color))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .line_height(px(16.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.fg)
                                    .child(spec.title),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_size(px(11.5))
                                    .line_height(px(15.0))
                                    .text_color(t.fg_muted)
                                    .child(spec.sub),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(9.0))
                            .when(review, |d| {
                                d.child(state_chip("Review", ChipTone::Review, &t))
                            })
                            .child(icon("chevron-right", 15.0, t.fg_muted)),
                    );
                list = list.child(row);
            }
        }

        let body = div()
            .id("tasks-scroll")
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(20.0))
                    .py(px(12.0))
                    .border_b_1()
                    .border_color(t.border)
                    .child(self.task_query.clone()),
            )
            .child(if !has_rows {
                div()
                    .px(px(20.0))
                    .py(px(18.0))
                    .text_size(px(12.0))
                    .text_color(t.fg_muted)
                    .child("No tasks match this search.")
                    .into_any_element()
            } else {
                list.into_any_element()
            });

        self.render_layer_shell(
            "tasks-backdrop",
            "tasks-layer",
            LayerDismiss::Tasks,
            false,
            header,
            body.into_any_element(),
            cx,
        )
    }

    pub(super) fn render_cart_overlay(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let (status, diff_res) = self.overview_status();
        let changes: Vec<DiffChange> = match &diff_res {
            Ok(diff) => diff.changes.clone(),
            Err(_) => Vec::new(),
        };
        let has_backup = match &diff_res {
            Ok(diff) => diff.has_backup,
            Err(_) => false,
        };
        let pending = match &diff_res {
            Ok(diff) => diff.pending_state,
            Err(_) => PendingState::NoBaseline,
        };
        let n = changes.len();
        let meta = if n == 0 {
            "No staged changes".to_string()
        } else {
            format!("{n} staged change{} · Review before applying", if n == 1 { "" } else { "s" })
        };
        let header = self.render_overlay_header(
            "Change cart",
            &meta,
            "cart-close",
            |this, cx| {
                this.cart_open = false;
                cx.notify();
            },
            &t,
            cx,
        );

        let declared: HashSet<String> = crate::state::list_packages(&self.cached_doc())
            .into_iter()
            .collect();
        let package_issues = self
            .packages
            .verify_cache
            .iter()
            .filter(|(attr, info)| declared.contains(*attr) && info.status.is_issue())
            .count();
        let ready = n > 0 && status.manifest_valid && package_issues == 0;
        let validation_title = if n == 0 {
            "No changes to apply"
        } else if ready {
            "Ready to apply"
        } else {
            "Needs attention"
        };
        let (v_fg, v_ic) = if ready || n == 0 {
            (t.success, "check-circle")
        } else {
            (t.error, "alert")
        };
        let mut validation_meta = if n == 0 {
            "Saved settings match the active baseline".to_string()
        } else if status.manifest_valid {
            format!(
                "Schema v2 valid · {} change{} staged",
                n,
                if n == 1 { "" } else { "s" }
            )
        } else {
            "Manifest validation failed · Fix errors before applying".to_string()
        };
        if package_issues > 0 {
            validation_meta.push_str(&format!(
                " · {} package verification issue{}",
                package_issues,
                if package_issues == 1 { "" } else { "s" }
            ));
        }
        if pending == PendingState::RebootRequired {
            validation_meta.push_str(" · Built for next boot");
        }

        let mut validation_right = div().flex().flex_none().items_center().gap(px(8.0));
        if ready && status.snapshot_count == 0 {
            validation_right = validation_right
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.warning)
                        .child(icon("alert", 13.0, t.warning))
                        .child("Restore point recommended"),
                )
                .child(
                    ws_btn("cart-snapshot", "Create snapshot", WBtn::Regular, true, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let cfg = this.cfg.clone();
                            this.run_action(
                                "Creating read-only Btrfs snapshot...",
                                None,
                                true,
                                move || create_snapshot(&cfg, "pre-apply"),
                                cx,
                            );
                        })),
                );
        } else if status.snapshot_count > 0 {
            validation_right = validation_right.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_size(px(11.5))
                    .text_color(t.fg_muted)
                    .child(icon("check-circle", 13.0, t.success))
                    .child(format!(
                        "{} snapshot{} available",
                        status.snapshot_count,
                        if status.snapshot_count == 1 { "" } else { "s" }
                    )),
            );
        }

        let validation_strip = div()
            .min_h(px(42.0))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.0))
            .pl(px(20.0))
            .pr(px(14.0))
            .py(px(5.0))
            .border_b_1()
            .border_color(t.border)
            .when(ready, |d| d.bg(t.success_soft))
            .when(!ready && n > 0, |d| d.bg(t.error_soft))
            .child(icon(v_ic, 14.0, v_fg))
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(v_fg)
                    .child(validation_title),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(11.5))
                    .line_height(px(15.0))
                    .text_color(t.fg_muted)
                    .child(validation_meta),
            )
            .child(validation_right);

        let mut rows: Vec<AnyElement> = Vec::new();
        if changes.is_empty() {
            rows.push(
                div()
                    .px(px(20.0))
                    .py(px(18.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.fg)
                            .child(match pending {
                                PendingState::Synced => "Everything is applied",
                                PendingState::NoBaseline => "No previous build to compare",
                                PendingState::RebootRequired => "Changes are staged for next boot",
                                PendingState::RebuildNeeded => "Changes are ready to build",
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(17.0))
                            .text_color(t.fg_muted)
                            .child(match &diff_res {
                                Ok(diff) => diff.reason.clone(),
                                Err(e) => e.clone(),
                            }),
                    )
                    .into_any_element(),
            );
        } else {
            for (ix, change) in changes.iter().enumerate() {
                let source = diff_source_label(&change.key);
                let edit_page = if change.key.starts_with("theme.") {
                    "themes"
                } else if change.key.starts_with("strata.extraPackages") || change.key == "extraPackages" {
                    "packages"
                } else if change.key.starts_with("features.") {
                    "profiles"
                } else if change.key.starts_with("persistence.") {
                    "persistence"
                } else if change.key.starts_with("security.") || change.key.starts_with("extraUsers") {
                    "security"
                } else if change.key.starts_with("services.")
                    || change.key.starts_with("desktop.")
                    || change.key.starts_with("profile")
                {
                    "profiles"
                } else {
                    "settings"
                };
                let before = truncate_value(&change.before, 26);
                let after = truncate_value(&change.after, 26);
                let edit_id = SharedString::from(format!("cart-edit-{ix}"));
                let row = div()
                    .min_h(px(54.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(20.0))
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .w(px(88.0))
                            .flex_none()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(10.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.fg_muted)
                            .child(source.to_uppercase()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .w_full()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_size(px(12.5))
                                    .line_height(px(16.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.fg)
                                    .child(humanize_change_key(&change.key)),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .font_family("JetBrains Mono")
                                    .text_size(px(11.0))
                                    .line_height(px(14.0))
                                    .text_color(t.fg_muted)
                                    .child(change.key.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(6.0))
                            .font_family("JetBrains Mono")
                            .text_size(px(11.5))
                            .line_height(px(15.0))
                            .child(div().text_color(t.error).child(before))
                            .child(div().text_color(t.fg_muted).font_family("Inter").child("→"))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.success)
                                    .child(after),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(2.0))
                            .child(
                                ws_btn(edit_id, "Edit", WBtn::Ghost, true, &t).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.cart_open = false;
                                        if edit_page == "settings" {
                                            this.settings.active_tab = 5;
                                        }
                                        this.switch_to_page(edit_page, cx);
                                    }),
                                ),
                            ),
                    );
                rows.push(row.into_any_element());
            }
        }

        let mut footer_left = div().flex_1().min_w(px(0.0)).flex().items_center().gap(px(8.0));
        if has_backup {
            footer_left = footer_left.child(
                ws_btn("cart-restore-backup", "Restore backup…", WBtn::Danger, true, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.open_confirm(
                            "Restore backup manifest",
                            "Overwrite manifest.json with manifest.json.bak?",
                            None,
                            "Restore backup",
                            true,
                            super::state::ConfirmAction::RestoreManifestBackup,
                            cx,
                        );
                    }),
                ),
            );
        } else {
            footer_left = footer_left.child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(11.5))
                    .line_height(px(15.0))
                    .text_color(t.fg_muted)
                    .child(if n > 0 {
                        format!(
                            "Applies all {} saved change{} together. Use Edit to change an item first.",
                            n,
                            if n == 1 { "" } else { "s" }
                        )
                    } else {
                        "Changes saved from any task collect here until the next build.".into()
                    }),
            );
        }

        let keep = ws_btn("cart-keep", if n > 0 { "Keep working" } else { "Close" }, WBtn::Ghost, false, &t)
            .on_click(cx.listener(|this, _, _, cx| {
                this.cart_open = false;
                cx.notify();
            }));
        let mut footer = div()
            .min_h(px(58.0))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.0))
            .pl(px(20.0))
            .pr(px(14.0))
            .border_t_1()
            .border_color(t.border)
            .child(footer_left)
            .child(keep);
        if n == 0 {
            footer = footer.child(
                ws_btn("cart-open-updates", "Open Updates", WBtn::Primary, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.cart_open = false;
                        this.switch_to_page("lifecycle", cx);
                    }),
                ),
            );
        } else if ready {
            footer = footer.child(
                ws_btn("cart-apply", "Apply & switch", WBtn::Primary, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        let cfg = this.cfg.clone();
                        let boot_only = this.lifecycle.boot_only;
                        this.cart_open = false;
                        this.spawn_worker(
                            "Building system closure for diff preview...",
                            move |tx| {
                                let res = build_and_preview_closure(&cfg, boot_only, &mut |ev| {
                                    let _ = tx.send(super::state::WorkerMsg::Progress(ev));
                                });
                                match res {
                                    Ok(prev) => {
                                        let _ = tx.send(super::state::WorkerMsg::PreviewReady(prev));
                                    }
                                    Err(e) => {
                                        let _ = tx.send(super::state::WorkerMsg::Finished {
                                            ok: false,
                                            summary: e,
                                        });
                                    }
                                }
                            },
                            cx,
                        );
                    }),
                ),
            );
        } else if status.manifest_valid {
            footer = footer.child(
                ws_btn("cart-fix", "Open Apps", WBtn::Regular, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.cart_open = false;
                        this.switch_to_page("packages", cx);
                    }),
                ),
            );
        } else {
            footer = footer.child(
                ws_btn("cart-fix", "Open Manifest", WBtn::Regular, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.cart_open = false;
                        this.settings.active_tab = 5;
                        this.switch_to_page("settings", cx);
                    }),
                ),
            );
        }

        let body = div()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(div().px(px(20.0)).py(px(8.0)).child(stage_path(2, false, &t)))
            .child(validation_strip)
            .child(
                div()
                    .id("cart-rows")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .child(footer);

        self.render_layer_shell(
            "cart-backdrop",
            "cart-layer",
            LayerDismiss::Cart,
            false,
            header,
            body.into_any_element(),
            cx,
        )
    }

    pub(super) fn render_active_tool_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let (title, subtitle) = self.header_meta();
        let header = self.render_overlay_header(
            &title,
            &subtitle,
            "layer-close",
            |this, cx| {
                this.switch_to_page("overview", cx);
            },
            &t,
            cx,
        );
        let page_body = self.render_active_page(window, cx);
        let error_banner = self.render_error_banner(cx);
        let scroll_id = format!("page-{}", self.active_page);
        let body = div()
            .id(SharedString::from(scroll_id))
            .flex_1()
            .min_h(px(0.0))
            .min_w(px(0.0))
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .px(px(24.0))
                    .py(px(18.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .when_some(error_banner, |d, banner| d.child(banner))
                    .child(page_body),
            );
        self.render_layer_shell(
            "tool-layer-backdrop",
            "tool-layer",
            LayerDismiss::Tool,
            true,
            header,
            body.into_any_element(),
            cx,
        )
    }
}
