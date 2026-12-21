//! Compact installer header, shared metadata, and the overflow menu.

use crate::VERSION;
use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight};

use super::design_system::{icon, icon_btn_icon, status_badge, BadgeTone};
use super::state::{nav_item_for, ModalState};
use super::StrataApp;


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
    pub(super) fn header_meta(&self) -> (String, String) {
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
