use crate::VERSION;
use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight};

use super::design_system::icon;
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
