//! Workspace 3: Diagnostics & Maintenance (`diagnostics`).

use super::design_system::{
    badge, btn, btn_click, code_pill, empty_state, list_row, loading_state, metric_tile,
    page_header, panel, section_header, split_two_col, BadgeTone, BtnVariant,
};
use super::state::ConfirmAction;
use super::StrataApp;
use crate::state::{add_persist_path, PersistKind, PersistScope};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};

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
            .gap(px(8.0))
            .child(btn_click(
                "dg-run",
                "Health Check",
                BtnVariant::Primary,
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
                "Strict Audit",
                BtnVariant::Tonal,
                self.diag.loading,
                &t,
                cx.listener(|this, _, _, cx| {
                    this.trigger_async_diagnostics(true, true, false, None, cx);
                }),
            ))
            .child(btn_click(
                "dg-fix",
                "Auto-Remediate Drift",
                BtnVariant::Danger,
                self.diag.loading,
                &t,
                cx.listener(|this, _, _, cx| {
                    this.open_confirm(
                        "Auto-Remediate Safe Drift",
                        "Automatically repair safe drift (e.g. persist unpersisted folders & fix secret permissions)?",
                        None,
                        "Run Auto-Remediation",
                        false,
                        ConfirmAction::AutoRemediateDrift,
                        cx,
                    );
                }),
            ))
            .into_any_element();

        let filter_bar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(6.0))
            .children(
                [
                    ("all", "All"),
                    ("issues", "Warnings & Failures"),
                    ("ok", "Passed"),
                    ("storage", "Storage & Store"),
                    ("nix_profiles", "Nix & Profiles"),
                ]
                .into_iter()
                .map(|(fid, flbl)| {
                    let active = self.diag.filter == fid;
                    let target = fid.to_string();
                    btn(
                        format!("dg-flt-{}", fid),
                        flbl,
                        if active {
                            BtnVariant::ChipActive
                        } else {
                            BtnVariant::ChipIdle
                        },
                        false,
                        &t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.diag.filter = target.clone();
                        cx.notify();
                    }))
                }),
            )
            .into_any_element();

        let maint_btns = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(6.0))
            .child(
                btn("dg-gc-jump", "Store GC →", BtnVariant::Tonal, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.switch_to_page("lifecycle", cx);
                    }),
                ),
            )
            .child(
                btn("dg-np-jump", "Nix Profiles →", BtnVariant::Tonal, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.switch_to_page("nix_profiles", cx);
                    }),
                ),
            )
            .into_any_element();

        let Some(ref rep) = self.diag.report.clone() else {
            return div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(page_header(
                    "Diagnostics & Drift Auditor",
                    "Non-blocking checks across mount topology, 0600 secrets, sched_ext, THP, PSI OOM, hardware drift, and ephemeral $HOME folders.",
                    Some(toolbar),
                    &t,
                ))
                .child(loading_state(
                    "Running system health, Nix store, symlink, and profile consistency checks...",
                    &t,
                ))
                .into_any_element();
        };

        let summary_row = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(12.0))
            .child(metric_tile(
                "PASSED",
                rep.ok_count.to_string(),
                "Subsystems verified",
                BadgeTone::Ok,
                &t,
            ))
            .child(metric_tile(
                "WARNINGS",
                rep.warn_count.to_string(),
                "Advisory drift or optional items",
                if rep.warn_count > 0 {
                    BadgeTone::Warn
                } else {
                    BadgeTone::Muted
                },
                &t,
            ))
            .child(metric_tile(
                "FAILURES",
                rep.fail_count.to_string(),
                if rep.fail_count == 0 {
                    "No blocking issues"
                } else {
                    "Requires remediation"
                },
                if rep.fail_count > 0 {
                    BadgeTone::Err
                } else {
                    BadgeTone::Ok
                },
                &t,
            ));

        let filtered_checks: Vec<_> = rep
            .checks
            .iter()
            .filter(|c| match self.diag.filter.as_str() {
                "issues" => c.status != "ok",
                "ok" => c.status == "ok",
                "storage" => c.category == "storage",
                "nix_profiles" => c.category == "nix_profiles" || c.name.contains("profile"),
                _ => true,
            })
            .collect();

        let checks_body: AnyElement = if filtered_checks.is_empty() {
            empty_state(
                "No Checks Match Filter",
                "Select 'All' above to view all subsystem check results.",
                &t,
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(filtered_checks.into_iter().map(|c| {
                    list_row(&t).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(badge(
                                c.status.to_ascii_uppercase(),
                                BadgeTone::from_status(c.status),
                                &t,
                            ))
                            .child(code_pill(c.category, &t))
                            .child(
                                div()
                                    .w(px(155.0))
                                    .flex_shrink_0()
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.fg)
                                    .child(c.name.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(200.0))
                                    .text_size(px(12.0))
                                    .text_color(t.fg_muted)
                                    .child(c.detail.clone()),
                            ),
                    )
                }))
                .into_any_element()
        };

        let checks_panel = panel(&t)
            .child(section_header(
                "Subsystem Health Checks",
                Some("Kernel, security, storage, and stateless runtime assertions"),
                Some(filter_bar),
                &t,
            ))
            .child(checks_body);

        let drift_body: AnyElement = if rep.unpersisted_home.is_empty() {
            empty_state(
                "Zero Ephemeral Home Drift",
                "All top-level $HOME directories and files are covered by declarative persistence.",
                &t,
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(rep.unpersisted_home.iter().enumerate().map(|(idx, item)| {
                    let fname = item.name.clone();
                    let kind = if item.is_dir {
                        PersistKind::Directory
                    } else {
                        PersistKind::File
                    };
                    list_row(&t)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(180.0))
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(code_pill(format!("~/{}", item.name), &t))
                                .child(badge(
                                    if item.is_dir {
                                        "EPHEMERAL DIR"
                                    } else {
                                        "EPHEMERAL FILE"
                                    },
                                    BadgeTone::Warn,
                                    &t,
                                )),
                        )
                        .child(
                            btn(
                                format!("dg-persist-{}", idx),
                                "Persist",
                                BtnVariant::Tonal,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let cfg = this.cfg.clone();
                                    let f = fname.clone();
                                    this.run_save(
                                        None,
                                        move || {
                                            add_persist_path(&cfg, PersistScope::User, kind, &f)
                                        },
                                        cx,
                                    );
                                },
                            )),
                        )
                }))
                .into_any_element()
        };

        let drift_panel = panel(&t)
            .child(section_header(
                "Ephemeral $HOME Drift",
                Some("Top-level ~/ directories and files not yet declared in /persist (reset on reboot)"),
                None,
                &t,
            ))
            .child(drift_body);

        let sugg_body: AnyElement = if rep.suggestions.is_empty() {
            empty_state("System Aligned", "No recommended remediation actions.", &t)
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(rep.suggestions.iter().map(|s| {
                    list_row(&t).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(badge("TIP", BadgeTone::Info, &t))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(180.0))
                                    .text_size(px(12.0))
                                    .text_color(t.fg)
                                    .child(s.clone()),
                            ),
                    )
                }))
                .into_any_element()
        };

        let sugg_panel = panel(&t)
            .child(section_header(
                "Maintenance & Recommended Actions",
                Some("Prioritized guidance and direct links to remediation tools"),
                Some(maint_btns),
                &t,
            ))
            .child(sugg_body);

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "Diagnostics & Drift Auditor",
                "Non-blocking checks across mount topology, 0600 secrets, sched_ext, THP, PSI OOM, hardware drift, and ephemeral $HOME folders.",
                Some(toolbar),
                &t,
            ))
            .child(summary_row)
            .when(self.diag.loading, |d| {
                d.child(loading_state("Refreshing diagnostics report...", &t))
            })
            .child(checks_panel)
            .child(split_two_col(drift_panel.into_any_element(), sugg_panel.into_any_element()))
            .into_any_element()
    }
}
