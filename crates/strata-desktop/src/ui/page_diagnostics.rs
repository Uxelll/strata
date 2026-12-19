//! Diagnostics and maintenance (`diagnostics`).

use super::design_system::{
    btn, btn_click, code_inline, row, row_icon, row_text, rows_card, section_title, segment,
    segmented_bar, status_card, status_text, BadgeTone, BtnVariant,
};
use super::state::ConfirmAction;
use super::StrataApp;
use crate::state::{add_persist_path, PersistKind, PersistScope};
use gpui::{div, prelude::*, px, AnyElement, Context, Div, Window};

fn humanize_check_name(name: &str) -> String {
    let mut out = name.replace('_', " ");
    if let Some(first) = out.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    out
}

impl StrataApp {
    pub(super) fn render_page_diagnostics(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;

        let toolbar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(btn_click(
                "dg-run",
                "Health check",
                BtnVariant::Suggested,
                self.diag.loading,
                &t,
                cx.listener(|this, _, _, cx| {
                    this.trigger_async_diagnostics(
                        false,
                        false,
                        false,
                        Some("Health check complete."),
                        cx,
                    );
                }),
            ))
            .child(btn_click(
                "dg-strict",
                "Strict audit",
                BtnVariant::Regular,
                self.diag.loading,
                &t,
                cx.listener(|this, _, _, cx| {
                    this.trigger_async_diagnostics(true, true, false, None, cx);
                }),
            ))
            .child(btn_click(
                "dg-fix",
                "Auto-remediate drift",
                BtnVariant::Danger,
                self.diag.loading,
                &t,
                cx.listener(|this, _, _, cx| {
                    this.open_confirm(
                        "Auto-remediate safe drift",
                        "Automatically repair safe drift (for example, persist unpersisted folders and fix secret permissions)?",
                        None,
                        "Run auto-remediation",
                        false,
                        ConfirmAction::AutoRemediateDrift,
                        cx,
                    );
                }),
            ))
            .into_any_element();

        let Some(ref rep) = self.diag.report.clone() else {
            return div()
                .w_full()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(18.0))
                .child(status_card(
                    "health",
                    BadgeTone::Info,
                    "Check system health",
                    "Run a health check to verify boot, storage, services, and configuration.",
                    Some(toolbar),
                    &t,
                ))
                .child(
                    rows_card(
                        &t,
                        vec![row(&t)
                            .child(row_icon("refresh", BadgeTone::Info, &t))
                            .child(row_text(
                                "Running checks…",
                                "System health, Nix store, symlink, and profile consistency checks are in progress.",
                                &t,
                            ))],
                    ),
                )
                .into_any_element();
        };

        let (hero_tone, hero_icon, hero_title, hero_body) = if rep.fail_count > 0 {
            (
                BadgeTone::Err,
                "alert",
                format!("{} issue{} need attention", rep.fail_count, if rep.fail_count == 1 { "" } else { "s" }),
                format!(
                    "{} checks passed · {} warnings · {} failures",
                    rep.ok_count, rep.warn_count, rep.fail_count
                ),
            )
        } else if rep.warn_count > 0 {
            (
                BadgeTone::Warn,
                "alert",
                "System health needs a little attention".into(),
                format!(
                    "{} checks passed · {} advisory warning{}",
                    rep.ok_count,
                    rep.warn_count,
                    if rep.warn_count == 1 { "" } else { "s" }
                ),
            )
        } else {
            (
                BadgeTone::Ok,
                "check-circle",
                "Your system looks healthy".into(),
                format!("{} checks passed · No issues found", rep.ok_count),
            )
        };
        let hero = status_card(
            hero_icon,
            hero_tone,
            hero_title,
            hero_body,
            Some(toolbar),
            &t,
        );

        let filter_bar = segmented_bar(&t)
            .child(segment("dg-flt-all", "All", self.diag.filter == "all", &t).on_click(
                cx.listener(|this, _, _, cx| {
                    this.diag.filter = "all".into();
                    cx.notify();
                }),
            ))
            .child(
                segment(
                    "dg-flt-issues",
                    "Needs attention",
                    self.diag.filter == "issues",
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.diag.filter = "issues".into();
                    cx.notify();
                })),
            )
            .child(
                segment("dg-flt-ok", "Passed", self.diag.filter == "ok", &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.diag.filter = "ok".into();
                        cx.notify();
                    }),
                ),
            )
            .child(
                segment(
                    "dg-flt-storage",
                    "Storage & store",
                    self.diag.filter == "storage",
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.diag.filter = "storage".into();
                    cx.notify();
                })),
            )
            .child(segment("dg-flt-nix", "Nix", self.diag.filter == "nix", &t).on_click(
                cx.listener(|this, _, _, cx| {
                    this.diag.filter = "nix".into();
                    cx.notify();
                }),
            ));

        let filtered_checks: Vec<_> = rep
            .checks
            .iter()
            .filter(|c| match self.diag.filter.as_str() {
                "issues" => c.status != "ok",
                "ok" => c.status == "ok",
                "storage" => c.category == "storage",
                "nix" => c.category == "nix" || c.name.contains("profile"),
                _ => true,
            })
            .collect();

        let checks_body: Div = if filtered_checks.is_empty() {
            rows_card(
                &t,
                vec![row(&t)
                    .child(row_icon("check-circle", BadgeTone::Muted, &t))
                    .child(row_text(
                        "No checks match this filter",
                        "Choose “All” to view every subsystem result.",
                        &t,
                    ))],
            )
        } else {
            let rows: Vec<Div> = filtered_checks
                .into_iter()
                .map(|c| {
                    let tone = BadgeTone::from_status(c.status);
                    row(&t)
                        .child(row_icon(
                            if tone == BadgeTone::Ok { "check-circle" } else { "alert" },
                            tone,
                            &t,
                        ))
                        .child(row_text(
                            humanize_check_name(&c.name),
                            format!("{} · {}", c.category, c.detail),
                            &t,
                        ))
                        .child(status_text(
                            if tone == BadgeTone::Ok { "check-circle" } else { "alert" },
                            c.status,
                            tone,
                            &t,
                        ))
                })
                .collect();
            rows_card(&t, rows)
        };
        let checks_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "System checks",
                Some("Kernel, security, storage, and stateless runtime assertions"),
                Some(filter_bar.into_any_element()),
                &t,
            ))
            .child(checks_body);

        // Unpersisted home files.
        let drift_body = if rep.unpersisted_home.is_empty() {
            rows_card(
                &t,
                vec![row(&t)
                    .child(row_icon("check-circle", BadgeTone::Ok, &t))
                    .child(row_text(
                        "No files at risk",
                        "All top-level home directories and files are covered by declarative persistence.",
                        &t,
                    ))],
            )
        } else {
            let rows: Vec<Div> = rep
                .unpersisted_home
                .iter()
                .enumerate()
                .map(|(idx, item)| {
                    let fname = item.name.clone();
                    let kind = if item.is_dir {
                        PersistKind::Directory
                    } else {
                        PersistKind::File
                    };
                    row(&t)
                        .child(row_icon("folder", BadgeTone::Warn, &t))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(180.0))
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(code_inline(format!("~/{}", item.name), &t))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.fg_muted)
                                        .child(if item.is_dir {
                                            "Folder · currently reset on reboot"
                                        } else {
                                            "File · currently reset on reboot"
                                        }),
                                ),
                        )
                        .child(
                            btn(
                                format!("dg-persist-{}", idx),
                                "Keep across restarts",
                                BtnVariant::Regular,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let cfg = this.cfg.clone();
                                let f = fname.clone();
                                this.run_save(
                                    None,
                                    move || add_persist_path(&cfg, PersistScope::User, kind, &f),
                                    cx,
                                );
                            })),
                        )
                })
                .collect();
            rows_card(&t, rows)
        };
        let drift_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "Files at risk in your home folder",
                Some("Top-level items not yet covered by persistence are reset on reboot"),
                None,
                &t,
            ))
            .child(drift_body);

        // Suggestions and cleanup link.
        let suggestions_body = if rep.suggestions.is_empty() {
            rows_card(
                &t,
                vec![row(&t)
                    .child(row_icon("check-circle", BadgeTone::Ok, &t))
                    .child(row_text(
                        "System aligned",
                        "No recommended remediation actions.",
                        &t,
                    ))],
            )
        } else {
            let rows: Vec<Div> = rep
                .suggestions
                .iter()
                .map(|s| {
                    row(&t)
                        .items_start()
                        .child(row_icon("info", BadgeTone::Info, &t))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(12.5))
                                .line_height(px(18.0))
                                .text_color(t.fg_secondary)
                                .child(s.clone()),
                        )
                })
                .collect();
            rows_card(&t, rows)
        };
        let cleanup_btn = btn(
            "dg-gc-jump",
            "Open storage cleanup",
            BtnVariant::Regular,
            false,
            &t,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.expanded_sections.insert("cleanup");
            this.switch_to_page("lifecycle", cx);
        }))
        .into_any_element();
        let suggestions_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "Recommended actions",
                Some("Start with the issues listed first."),
                Some(cleanup_btn),
                &t,
            ))
            .child(suggestions_body);

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(hero)
            .when(self.diag.loading, |d| {
                d.child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .px(px(14.0))
                        .py(px(10.0))
                        .rounded(px(10.0))
                        .bg(t.accent_soft)
                        .text_size(px(12.5))
                        .text_color(t.fg_secondary)
                        .child("Refreshing diagnostics report…"),
                )
            })
            .child(suggestions_section)
            .child(checks_section)
            .child(drift_section)
            .into_any_element()
    }
}
