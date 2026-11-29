//! Application Chrome Rendering: StrataOS Origin Header Bar, Focused & Advanced
//! Navigation Sidebar, Contextual Pillar Sub-Navigation, and On-Demand Console Drawer.

use crate::hardware::read_memory_telemetry;
use crate::state::list_packages;
use crate::VERSION;
use gpui::{div, prelude::*, px, AnyElement, Context};

use super::design_system::{self, badge, btn, progress_bar, BadgeTone, BtnVariant};
use super::state::{
    origin_pillar_for_page, NavItem, NAV_GROUPS, NAV_ITEMS, ORIGIN_PILLARS,
};
use super::StrataApp;

impl StrataApp {
    pub(super) fn render_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let is_origin = self
            .cached_shell
            .as_ref()
            .map(|s| s.status.edition == "origin")
            .unwrap_or(true);

        let page_title = if self.focused_mode && !self.installer_mode {
            origin_pillar_for_page(&self.active_page)
                .map(|p| p.title)
                .or_else(|| {
                    NAV_ITEMS
                        .iter()
                        .find(|n| n.id == self.active_page)
                        .map(|n| n.title)
                })
                .unwrap_or("Home")
        } else {
            NAV_ITEMS
                .iter()
                .find(|n| n.id == self.active_page)
                .map(|n| n.title)
                .unwrap_or("Overview")
        };

        let (sync_label, sync_tone) = match &self.cached_shell {
            Some(s) => match &s.diff {
                Ok(d) => match d.pending_state {
                    crate::lifecycle::PendingState::RebuildNeeded => (
                        format!("{} pending", d.changes.len().max(1)),
                        BadgeTone::Warn,
                    ),
                    crate::lifecycle::PendingState::RebootRequired => {
                        ("Reboot staged".into(), BadgeTone::Warn)
                    }
                    crate::lifecycle::PendingState::Synced => ("Synced".into(), BadgeTone::Ok),
                    crate::lifecycle::PendingState::NoBaseline => {
                        ("Baseline".into(), BadgeTone::Info)
                    }
                },
                Err(_) => ("Check error".into(), BadgeTone::Err),
            },
            None => ("Loading...".into(), BadgeTone::Muted),
        };

        div()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .overflow_hidden()
            .h(px(46.0))
            .px(px(14.0))
            .bg(t.header_bg)
            .border_b_1()
            .border_color(t.hairline)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .when(!self.installer_mode, |d| {
                        d.child(
                            design_system::icon_btn("hdr-sidebar-toggle", "☰", &t).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.sidebar_visible = !this.sidebar_visible;
                                    cx.notify();
                                }),
                            ),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(7.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.fg)
                                    .child(if is_origin {
                                        "StrataOS Origin"
                                    } else {
                                        "StrataOS"
                                    }),
                            )
                            .when(!is_origin, |d| {
                                d.child(badge("STANDARD", BadgeTone::Muted, &t))
                            })
                            .child(div().text_size(px(12.0)).text_color(t.fg_muted).child("/"))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(t.fg_muted)
                                    .child(page_title),
                            ),
                    ),
            )
            .when(!self.installer_mode, |d| {
                d.child(
                    div()
                        .id("hdr-cmd-palette")
                        .flex_1()
                        .max_w(px(300.0))
                        .min_w(px(90.0))
                        .h(px(30.0))
                        .px(px(10.0))
                        .overflow_hidden()
                        .rounded(px(6.0))
                        .bg(t.inset_bg)
                        .border_1()
                        .border_color(t.hairline)
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.hover_wash).border_color(t.hairline_strong))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_command_palette(window, cx);
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(12.0))
                                .text_color(t.fg_muted)
                                .child("Search workspaces or actions..."),
                        )
                        .child(design_system::code_pill("Ctrl+K", &t).text_size(px(10.0))),
                )
            })
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .when(self.installer_mode, |d| {
                        let mem = read_memory_telemetry().format_compact();
                        d.child(design_system::code_pill(mem, &t))
                    })
                    .when(self.cfg.dry_run.value, |d| {
                        d.child(
                            div()
                                .id("hdr-dry-run-active")
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cfg
                                        .dry_run
                                        .set(false, strata_core::config::Origin::Override);
                                    this.set_status(true, "Simulation (Dry-Run) disabled.", cx);
                                }))
                                .child(badge("SIMULATION · EXIT", BadgeTone::Warn, &t)),
                        )
                    })
                    .when(!self.installer_mode, |d| {
                        d.child(
                            div()
                                .id("hdr-sync-pill")
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.switch_to_page("lifecycle", cx);
                                }))
                                .child(badge(sync_label, sync_tone, &t)),
                        )
                    })
                    .child(
                        design_system::icon_btn("hdr-console-toggle", ">_", &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.toggle_console(cx);
                            }),
                        ),
                    )
                    .child(
                        design_system::icon_btn("hdr-refresh", "↻", &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.mark_all_dirty();
                                this.refresh_shell_snapshot(cx);
                                let p = this.active_page.clone();
                                this.refresh_page_state(&p, true, cx);
                                this.set_status(true, "Refreshed active workspace state.", cx);
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_origin_subnav(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.focused_mode || self.installer_mode {
            return None;
        }
        let pillar = origin_pillar_for_page(&self.active_page)?;
        if pillar.tabs.len() <= 1 {
            return None;
        }
        let t = self.tokens;

        Some(
            div()
                .w_full()
                .min_w_0()
                .flex_shrink_0()
                .pb(px(10.0))
                .border_b_1()
                .border_color(t.hairline)
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .children(pillar.tabs.iter().map(|tab| {
                            let active = self.active_page == tab.page_id;
                            let pid = tab.page_id;
                            btn(
                                format!("subnav-{}", tab.page_id),
                                tab.label,
                                if active {
                                    BtnVariant::ChipActive
                                } else {
                                    BtnVariant::ChipIdle
                                },
                                false,
                                &t,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.switch_to_page(pid, cx);
                            }))
                        })),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.fg_muted)
                        .child(pillar.subtitle),
                )
                .into_any_element(),
        )
    }

    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let is_origin = self
            .cached_shell
            .as_ref()
            .map(|s| s.status.edition == "origin")
            .unwrap_or(true);
        let meta_txt = match &self.cached_shell {
            Some(s) => format!(
                "{} · {} · gen {}",
                s.status.hostname, s.status.profile, s.status.current_generation
            ),
            None => "Loading...".into(),
        };

        let pending_badge = self.cached_shell.as_ref().and_then(|s| match &s.diff {
            Ok(d) if d.pending_state == crate::lifecycle::PendingState::RebuildNeeded => {
                Some((format!("{}", d.changes.len().max(1)), BadgeTone::Warn))
            }
            _ => None,
        });
        let pkg_count_badge = self.cached_shell.as_ref().map(|s| {
            let n = list_packages(&s.doc).len();
            (format!("{}", n), BadgeTone::Info)
        });
        let diag_badge = self.diag.report.as_ref().and_then(|r| {
            if r.fail_count > 0 {
                Some((format!("{}!", r.fail_count), BadgeTone::Err))
            } else if r.warn_count > 0 {
                Some((format!("{}", r.warn_count), BadgeTone::Warn))
            } else {
                None
            }
        });
        let nix_badge = self.nix_profiles.snapshot.as_ref().map(|s| {
            let broken = s
                .profiles
                .iter()
                .any(|p| p.format == crate::nix_profiles::ProfileFormat::Broken);
            (
                format!("{}", s.profiles.len()),
                if broken {
                    BadgeTone::Err
                } else {
                    BadgeTone::Info
                },
            )
        });

        let nav_content: AnyElement = if self.focused_mode {
            let active_pillar_id = origin_pillar_for_page(&self.active_page).map(|p| p.id);
            let installer_active = self.active_page == "installer";
            div()
                .id("sidebar-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(10.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .children(ORIGIN_PILLARS.iter().map(|pillar| {
                    let active = active_pillar_id == Some(pillar.id);
                    let target_page = pillar.default_page;
                    let pillar_badge = match pillar.id {
                        "system" => pending_badge.clone().or_else(|| diag_badge.clone()),
                        "software" => pkg_count_badge.clone(),
                        _ => None,
                    };
                    div()
                        .id(gpui::SharedString::from(format!("pillar-{}", pillar.id)))
                        .w_full()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(px(7.0))
                        .cursor_pointer()
                        .bg(if active { t.primary_soft } else { t.sidebar_bg })
                        .border_1()
                        .border_color(if active {
                            t.primary_border
                        } else {
                            t.sidebar_bg
                        })
                        .hover({
                            let hw = t.hover_wash;
                            move |s| if active { s } else { s.bg(hw) }
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.switch_to_page(target_page, cx);
                        }))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(9.0))
                                .child(
                                    div()
                                        .w(px(15.0))
                                        .flex_shrink_0()
                                        .text_size(px(13.0))
                                        .text_color(if active { t.primary } else { t.fg_muted })
                                        .child(pillar.icon_glyph),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .flex()
                                        .flex_col()
                                        .gap(px(1.0))
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_size(px(12.5))
                                                .font_weight(if active {
                                                    gpui::FontWeight::SEMIBOLD
                                                } else {
                                                    gpui::FontWeight::MEDIUM
                                                })
                                                .text_color(if active { t.primary } else { t.fg })
                                                .child(pillar.title),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_size(px(10.5))
                                                .text_color(t.fg_muted)
                                                .child(pillar.subtitle),
                                        ),
                                ),
                        )
                        .children(pillar_badge.map(|(txt, tone)| badge(txt, tone, &t)))
                }))
                .child(div().w_full().h(px(1.0)).my(px(6.0)).bg(t.hairline))
                .child(
                    div()
                        .id("pillar-installer")
                        .w_full()
                        .px(px(10.0))
                        .py(px(6.5))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .bg(if installer_active {
                            t.primary_soft
                        } else {
                            t.sidebar_bg
                        })
                        .border_1()
                        .border_color(if installer_active {
                            t.primary_border
                        } else {
                            t.sidebar_bg
                        })
                        .hover({
                            let hw = t.hover_wash;
                            move |s| if installer_active { s } else { s.bg(hw) }
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.switch_to_page("installer", cx);
                        }))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(9.0))
                        .child(
                            div()
                                .w(px(15.0))
                                .flex_shrink_0()
                                .text_size(px(12.0))
                                .text_color(if installer_active {
                                    t.primary
                                } else {
                                    t.fg_muted
                                })
                                .child("⬇"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(if installer_active {
                                    t.primary
                                } else {
                                    t.fg_muted
                                })
                                .child("System Installer"),
                        ),
                )
                .into_any_element()
        } else {
            div()
                .id("sidebar-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(10.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(NAV_GROUPS.iter().map(|&group| {
                    let items: Vec<&NavItem> =
                        NAV_ITEMS.iter().filter(|i| i.group == group).collect();
                    div()
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .px(px(8.0))
                                .pt(px(10.0))
                                .pb(px(4.0))
                                .text_size(px(10.0))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(t.fg_muted)
                                .child(group),
                        )
                        .children(items.into_iter().map(|item| {
                            let active = self.active_page == item.id;
                            let pid = item.id;
                            let item_badge = match item.id {
                                "lifecycle" => pending_badge.clone(),
                                "packages" => pkg_count_badge.clone(),
                                "diagnostics" => diag_badge.clone(),
                                "nix_profiles" => nix_badge.clone(),
                                _ => None,
                            };
                            div()
                                .id(gpui::SharedString::from(format!("nav-{}", item.id)))
                                .w_full()
                                .px(px(9.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .bg(if active { t.primary_soft } else { t.sidebar_bg })
                                .border_1()
                                .border_color(if active {
                                    t.primary_border
                                } else {
                                    t.sidebar_bg
                                })
                                .hover({
                                    let hw = t.hover_wash;
                                    move |s| if active { s } else { s.bg(hw) }
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.switch_to_page(pid, cx);
                                }))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .w(px(14.0))
                                                .flex_shrink_0()
                                                .text_size(px(12.0))
                                                .text_color(if active {
                                                    t.primary
                                                } else {
                                                    t.fg_muted
                                                })
                                                .child(item.icon_glyph),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_size(px(12.5))
                                                .font_weight(if active {
                                                    gpui::FontWeight::SEMIBOLD
                                                } else {
                                                    gpui::FontWeight::MEDIUM
                                                })
                                                .text_color(if active { t.primary } else { t.fg })
                                                .child(item.title),
                                        ),
                                )
                                .children(item_badge.map(|(txt, tone)| badge(txt, tone, &t)))
                        }))
                }))
                .into_any_element()
        };

        div()
            .w(px(236.0))
            .flex_shrink_0()
            .h_full()
            .bg(t.sidebar_bg)
            .border_r_1()
            .border_color(t.hairline)
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(14.0))
                    .py(px(12.0))
                    .border_b_1()
                    .border_color(t.hairline)
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(7.0))
                                    .child(
                                        div()
                                            .size(px(8.0))
                                            .rounded(px(999.0))
                                            .bg(t.primary),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(t.fg)
                                            .child(if is_origin {
                                                "StrataOS Origin"
                                            } else {
                                                "StrataOS"
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(t.fg_muted)
                                    .child(VERSION),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(11.0))
                            .text_color(t.fg_muted)
                            .child(meta_txt),
                    ),
            )
            .child(nav_content)
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(10.0))
                    .py(px(8.0))
                    .border_t_1()
                    .border_color(t.hairline)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        btn(
                            "sb-mode-toggle",
                            if self.focused_mode {
                                "All Workspaces"
                            } else {
                                "Origin Focused"
                            },
                            BtnVariant::ChipIdle,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.focused_mode = !this.focused_mode;
                            cx.notify();
                        })),
                    )
                    .child(
                        design_system::icon_btn("sb-console-btn", ">_", &t).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.toggle_console(cx);
                            },
                        )),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_console(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        div()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .bg(t.surface)
            .border_t_1()
            .border_color(t.hairline)
            .px(px(14.0))
            .py(px(6.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(badge(
                                if self.worker_busy {
                                    "RUNNING"
                                } else {
                                    "CONSOLE"
                                },
                                if self.worker_busy {
                                    BadgeTone::Info
                                } else {
                                    BadgeTone::Muted
                                },
                                &t,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_size(px(11.5))
                                    .text_color(t.fg_muted)
                                    .child(self.worker_detail.clone()),
                            ),
                    )
                    .children(self.worker_progress.map(|frac| {
                        div()
                            .w(px(160.0))
                            .flex_shrink_0()
                            .child(progress_bar(frac, None, &t))
                    }))
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                btn(
                                    "con-expand",
                                    if self.console_expanded {
                                        "Hide Log"
                                    } else {
                                        "Show Log"
                                    },
                                    BtnVariant::ChipIdle,
                                    false,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.console_expanded = !this.console_expanded;
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                btn("con-clear", "Clear", BtnVariant::ChipIdle, false, &t)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.console_lines.clear();
                                        this.worker_detail = "Ready".into();
                                        cx.notify();
                                    })),
                            )
                            .child(design_system::icon_btn("con-hide", "✕", &t).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.console_visible = false;
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .when(self.console_expanded, |d| {
                let start = self.console_lines.len().saturating_sub(140);
                let tail: Vec<String> = self.console_lines.iter().skip(start).cloned().collect();
                d.child(
                    div()
                        .id("console-log-scroll")
                        .w_full()
                        .h(px(150.0))
                        .overflow_y_scroll()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(t.console_bg)
                        .border_1()
                        .border_color(t.hairline)
                        .font_family("JetBrains Mono")
                        .text_size(px(11.0))
                        .text_color(t.fg)
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .when(tail.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_color(t.fg_muted)
                                    .child("Operation logs appear here."),
                            )
                        })
                        .children(
                            tail.into_iter()
                                .map(|ln| div().w_full().min_w_0().flex_shrink_0().child(ln)),
                        ),
                )
            })
            .into_any_element()
    }
}
