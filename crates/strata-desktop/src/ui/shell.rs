//! GNOME-style application chrome: sidebar navigation, header bar, primary
//! menu, and session feedback. The shell has one navigation model; the old
//! focused/advanced dual sidebar and pillar sub-navigation were removed.

use crate::lifecycle::PendingState;
use crate::VERSION;
use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight};

use super::design_system::{icon, icon_btn_icon, status_badge, BadgeTone};
use super::state::{nav_item_for, ModalState, NAV_GROUPS, NAV_ITEMS};
use super::StrataApp;

fn strata_mark(t: &crate::theme::DesignTokens) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.4))
        .w(px(18.0))
        .child(div().w(px(18.0)).h(px(3.0)).rounded(px(2.0)).bg(t.accent))
        .child(div().w(px(13.0)).h(px(3.0)).rounded(px(2.0)).bg(t.accent))
        .child(div().w(px(8.0)).h(px(3.0)).rounded(px(2.0)).bg(t.accent))
        .into_any_element()
}

fn menu_item(
    id: &'static str,
    icon_name: &'static str,
    label: &'static str,
    shortcut: &'static str,
    t: &crate::theme::DesignTokens,
) -> gpui::Stateful<gpui::Div> {
    let muted = t.fg_muted;
    let fg = t.fg;
    div()
        .id(id)
        .w_full()
        .min_h(px(34.0))
        .px(px(9.0))
        .py(px(5.0))
        .rounded(px(7.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(9.0))
        .cursor_pointer()
        .text_color(fg)
        .text_size(px(12.5))
        .hover(move |s| s.bg(t.hover))
        .child(icon(icon_name, 15.0, muted))
        .child(div().flex_1().min_w_0().child(label))
        .when(!shortcut.is_empty(), |d| {
            d.child(
                div()
                    .flex_shrink_0()
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .bg(t.card_alt_bg)
                    .text_color(muted)
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(shortcut),
            )
        })
}

impl StrataApp {
    fn header_meta(&self) -> (String, String) {
        if self.installer_mode {
            const STEPS: [&str; 6] = ["Welcome", "Disk", "Account", "Setup", "Review", "Install"];
            let step = self.installer.current_step.min(5);
            return (
                "Install StrataOS".into(),
                format!("{} · Step {} of 6", STEPS[step], step + 1),
            );
        }
        if let Some(app) = &self.packages.detail {
            if self.active_page == "packages" {
                return (
                    app.name.clone(),
                    format!("{} · App details", app.hit.attr),
                );
            }
        }
        let item = nav_item_for(&self.active_page);
        (
            item.map(|i| i.title).unwrap_or("Overview").to_string(),
            item.map(|i| i.subtitle).unwrap_or("").to_string(),
        )
    }

    pub(super) fn render_headerbar(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let (title, subtitle) = self.header_meta();

        let left = div().w_full().flex().items_center().justify_start().gap(px(2.0));
        let left = if !self.installer_mode && compact {
            left.child(
                icon_btn_icon("hdr-sidebar-open", "menu", &t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.sidebar_open = true;
                        cx.notify();
                    },
                )),
            )
        } else {
            left
        };

        let left = left.when(self.cfg.dry_run.value, |left| {
            left.child(
                status_badge("Exit simulation", BadgeTone::Warn, &t)
                    .id("exit-simulation")
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.cfg.dry_run.value && this.active_modal.is_none()
                            && !this.worker_busy && !this.installer.job_active
                        {
                            this.execute_palette_target("act:toggle_dry_run", cx);
                        }
                    })),
            )
        });

        let right = if self.installer_mode {
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_end()
                .child(div().w(px(34.0)).h(px(34.0)))
        } else {
            let mut right = div()
                .w_full()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(1.0));
            right = right
                .child(icon_btn_icon("hdr-search", "search", &t).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.open_command_palette(window, cx);
                    },
                )))
                .child(icon_btn_icon("hdr-refresh", "refresh", &t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.mark_all_dirty();
                        this.refresh_shell_snapshot(cx);
                        let page = this.active_page.clone();
                        this.refresh_page_state(&page, true, cx);
                        this.set_status(true, "System information refreshed.", cx);
                    },
                )))
                .child({
                    let mut b = icon_btn_icon("hdr-activity", "activity", &t);
                    if self.worker_busy {
                        b = b.bg(t.accent_soft);
                    }
                    b.on_click(cx.listener(|this, _, _, cx| this.toggle_console(cx)))
                })
                .child(icon_btn_icon("hdr-menu", "more", &t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.menu_open = !this.menu_open;
                        cx.notify();
                    },
                )));
            right
        };

        div()
            .w_full()
            .min_w_0()
            .h(px(52.0))
            .flex_shrink_0()
            .px(px(10.0))
            .grid()
            .grid_cols(3)
            .items_center()
            .bg(t.headerbar_bg)
            .border_b_1()
            .border_color(t.border)
            .child(left)
            .child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .line_height(px(15.0))
                    .child(
                        div()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.fg)
                            .whitespace_nowrap()
                            .child(title),
                    )
                    .child(
                        div()
                            .mt(px(2.0))
                            .max_w(px(520.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(11.5))
                            .text_color(t.fg_muted)
                            .child(subtitle),
                    ),
            )
            .child(right)
            .into_any_element()
    }

    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        let pending_count = self.cached_shell.as_ref().and_then(|s| match &s.diff {
            Ok(diff) if diff.pending_state == PendingState::RebuildNeeded => {
                Some(diff.changes.len().max(1))
            }
            _ => None,
        });
        let diag_attention = self
            .diag
            .report
            .as_ref()
            .map(|r| r.fail_count > 0 || r.warn_count > 0)
            .unwrap_or(false);

        let nav = div()
            .id("sidebar-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(8.0))
            .pb(px(12.0))
            .flex()
            .flex_col()
            .children(NAV_GROUPS.iter().map(|&group| {
                let items: Vec<_> = NAV_ITEMS.iter().filter(|item| item.group == group).collect();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(
                        div()
                            .px(px(10.0))
                            .pt(px(14.0))
                            .pb(px(5.0))
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.fg_muted)
                            .child(group),
                    )
                    .children(items.into_iter().map(|item| {
                        let active = !self.installer_mode
                            && self.active_page == item.id;
                        let page_id = item.id;
                        let fg = if active { t.accent } else { t.fg_secondary };
                        let icon_fg = if active { t.accent } else { t.fg_muted };
                        let mut row = div()
                            .id(gpui::SharedString::from(format!("nav-{}", item.id)))
                            .w_full()
                            .h(px(36.0))
                            .px(px(10.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .rounded(px(9.0))
                            .cursor_pointer()
                            .text_color(fg)
                            .text_size(px(13.5))
                            .font_weight(if active {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .when(active, |d| d.bg(t.accent_soft))
                            .hover(move |s| {
                                if active {
                                    s.bg(t.accent_soft)
                                } else {
                                    s.bg(t.hover).text_color(t.fg)
                                }
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.sidebar_open = false;
                                this.switch_to_page(page_id, cx);
                            }))
                            .child(icon(item.icon_name, 16.0, icon_fg))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(item.title),
                            );
                        if item.id == "lifecycle" {
                            if let Some(n) = pending_count {
                                row = row.child(status_badge(format!("{}", n), BadgeTone::Warn, &t));
                            }
                        }
                        if item.id == "diagnostics" && diag_attention {
                            row = row.child(div().size(px(7.0)).rounded(px(999.0)).bg(t.warning));
                        }
                        row
                    }))
            }));

        let device_name = self
            .cached_shell
            .as_ref()
            .map(|s| s.status.hostname.clone())
            .unwrap_or_else(|| "This device".into());
        let device_sub = self
            .cached_shell
            .as_ref()
            .map(|s| {
                format!(
                    "{} · Generation {}",
                    if s.status.edition == "origin" {
                        "StrataOS Origin"
                    } else {
                        "StrataOS"
                    },
                    super::design_system::generation_label(&s.status.current_generation)
                )
            })
            .unwrap_or_else(|| "Loading device…".into());

        div()
            .w(px(264.0))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(t.sidebar_bg)
            .border_r_1()
            .border_color(t.border)
            .child(
                div()
                    .h(px(52.0))
                    .flex_shrink_0()
                    .px(px(16.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(strata_mark(&t))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.fg)
                            .child("Control Center"),
                    ),
            )
            .child(nav)
            .child(
                div()
                    .flex_shrink_0()
                    .p(px(10.0))
                    .border_t_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .id("sidebar-device")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .px(px(8.0))
                            .py(px(7.0))
                            .rounded(px(10.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sidebar_open = false;
                                this.switch_to_page("overview", cx);
                            }))
                            .child(
                                div()
                                    .size(px(32.0))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(9.0))
                                    .bg(t.card_alt_bg)
                                    .border_1()
                                    .border_color(t.border)
                                    .child(icon("terminal", 17.0, t.fg_muted)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.fg)
                                            .child(device_name),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(t.fg_muted)
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .child(device_sub),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens;
        div()
            .absolute()
            .top(px(48.0))
            .right(px(10.0))
            .w(px(268.0))
            .p(px(6.0))
            .rounded(px(12.0))
            .bg(t.popover_bg)
            .border_1()
            .border_color(t.border)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(1.0))
            .child(
                menu_item("menu-refresh", "refresh", "Refresh system information", "Ctrl R", &t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu_open = false;
                        this.mark_all_dirty();
                        this.refresh_shell_snapshot(cx);
                        let page = this.active_page.clone();
                        this.refresh_page_state(&page, true, cx);
                        this.set_status(true, "System information refreshed.", cx);
                    })),
            )
            .child(
                menu_item("menu-search", "search", "Search pages and actions", "Ctrl K", &t)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.menu_open = false;
                        this.open_command_palette(window, cx);
                    })),
            )
            .child(
                menu_item("menu-activity", "activity", "Activity", "Ctrl J", &t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu_open = false;
                        this.toggle_console(cx);
                    })),
            )
            .child(div().h(px(1.0)).my(px(5.0)).mx(px(6.0)).bg(t.border))
            .child(
                menu_item("menu-about", "info", "About Control Center", "", &t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu_open = false;
                        this.active_modal = Some(ModalState::Info {
                            title: "About Control Center".into(),
                            subtitle: format!("StrataOS Control Center {}", VERSION),
                            body: format!(
                                "StrataOS Control Center {}\n\nA native GPUI companion for managing StrataOS applications, appearance, persistence, security, snapshots, and updates.\n\nPresentation follows GNOME Human Interface Guidelines: consistent Adwaita-style surfaces, grouped settings, keyboard-first search, and clear feedback.",
                                VERSION
                            ),
                        });
                        cx.notify();
                    })),
            )
            .into_any_element()
    }
}
