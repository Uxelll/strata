//! GNOME-style dialogs: alert confirmations, information sheets, closure
//! previews, file-path prompts, search/command palette, and the Activity sheet.

use crate::lifecycle::{activate_closure, cancel_closure_preview};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use std::path::PathBuf;

use super::design_system::{
    btn, icon, modal_shell, progress_bar, status_badge, BadgeTone, BtnVariant,
};
use super::state::{nav_item_for, ModalState};
use super::StrataApp;

impl StrataApp {
    fn render_build_log(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.tokens;
        let log = &self.build_log;
        let app = cx.entity();
        let body = div()
            .w_full()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .when_some(log.failure.clone(), |d, error| {
                d.child(div().text_sm().text_color(t.warning).child(error))
            })
            .child(
                div()
                    .h(px(360.0))
                    .min_h_0()
                    .p(px(12.0))
                    .rounded(px(9.0))
                    .bg(t.view_bg)
                    .child(
                        gpui::list(log.list.clone(), move |ix, _, cx| {
                            let line = app.read(cx).build_log.lines[ix].clone();
                            div()
                                .w_full()
                                .min_h(px(18.0))
                                .font_family("JetBrains Mono")
                                .text_size(px(12.0))
                                .line_height(px(18.0))
                                .text_color(t.fg_secondary)
                                .child(line)
                                .into_any_element()
                        })
                        .size_full(),
                    ),
            );
        let footer = div()
            .flex()
            .gap(px(8.0))
            .child(
                btn(
                    "build-copy",
                    if log.copied {
                        "Copied"
                    } else {
                        "Copy full log"
                    },
                    BtnVariant::Suggested,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                        this.build_log.lines.join("\n"),
                    ));
                    this.build_log.copied = true;
                    cx.notify();
                })),
            )
            .child(
                btn("build-close", "Close", BtnVariant::Regular, false, &t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.console_visible = false;
                        cx.notify();
                    },
                )),
            );
        let count = format!("{} lines", log.lines.len());
        modal_shell(
            "Build log",
            Some(&count),
            760.0,
            &t,
            body.into_any_element(),
            footer.into_any_element(),
        )
    }

    fn render_activity_dialog(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.tokens;
        let running = self.worker_busy;
        let title = if running {
            self.worker_title.clone()
        } else {
            "No operations running".into()
        };
        let detail = if running {
            self.worker_detail.clone()
        } else {
            "Background tasks and their log output will appear here.".into()
        };
        let tail: Vec<String> = self
            .console_lines
            .iter()
            .skip(self.console_lines.len().saturating_sub(120))
            .cloned()
            .collect();
        let log = if tail.is_empty() {
            "No activity has been recorded in this session.".to_string()
        } else {
            tail.join("\n")
        };
        let mut body = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .size(px(32.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(9.0))
                            .bg(if running {
                                t.accent_soft
                            } else {
                                t.success_soft
                            })
                            .child(icon(
                                if running { "refresh" } else { "check-circle" },
                                17.0,
                                if running { t.accent } else { t.success },
                            )),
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
                                    .text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(t.fg_muted)
                                    .child(detail),
                            ),
                    ),
            );
        if let Some(frac) = self.worker_progress {
            body = body.child(progress_bar(frac, None, &t));
        }
        body = body.child(
            div()
                .id("activity-log-scroll")
                .w_full()
                .min_w(px(0.0))
                .max_h(px(230.0))
                .overflow_y_scroll()
                .p(px(12.0))
                .rounded(px(9.0))
                .bg(t.view_bg)
                .border_1()
                .border_color(t.border)
                .font_family("JetBrains Mono")
                .text_size(px(11.0))
                .line_height(px(17.0))
                .text_color(t.fg_secondary)
                .child(div().w_full().min_w(px(0.0)).flex_shrink_0().child(log)),
        );
        let footer = div()
            .flex()
            .flex_row()
            .gap(px(8.0))
            .when(!self.build_log.lines.is_empty(), |d| {
                d.child(btn("activity-build", "Build log", BtnVariant::Regular, false, &t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.build_log.visible = true;
                        this.build_log.copied = false;
                        cx.notify();
                    })))
            })
            .child(
                btn("activity-clear", "Clear", BtnVariant::Flat, false, &t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.console_lines.clear();
                        if !this.build_log.recording {
                            this.build_log = Default::default();
                        }
                        this.worker_detail = "Ready".into();
                        cx.notify();
                    },
                )),
            )
            .child(
                btn("activity-close", "Close", BtnVariant::Regular, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.console_visible = false;
                        cx.notify();
                    }),
                ),
            )
            .into_any_element();
        modal_shell("Activity", None, 560.0, &t, body.into_any_element(), footer)
    }

    pub(super) fn render_modal_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.active_modal.is_none() && self.console_visible {
            let dialog = if self.build_log.visible {
                self.render_build_log(cx)
            } else {
                self.render_activity_dialog(cx)
            };
            return Some(
                div()
                    .id("modal-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(gpui::hsla(
                        0.0,
                        0.0,
                        0.0,
                        if self.tokens.is_light { 0.32 } else { 0.5 },
                    ))
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(24.0))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.console_visible = false;
                            cx.notify();
                        }),
                    )
                    .child(dialog.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| {
                            cx.stop_propagation();
                        }),
                    ))
                    .into_any_element(),
            );
        }
        let modal = self.active_modal.as_ref()?;
        let t = self.tokens;
        let is_search = matches!(modal, ModalState::CommandPalette { .. });

        let card = match modal {
            ModalState::Confirm {
                title,
                message,
                detail,
                confirm_label,
                danger,
                action,
            } => {
                let action_clone = action.clone();
                let body = div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .line_height(px(19.0))
                            .text_color(t.fg_secondary)
                            .child(message.clone()),
                    )
                    .children(detail.as_ref().map(|det| {
                        div()
                            .id("confirm-detail-scroll")
                            .w_full()
                            .min_w(px(0.0))
                            .max_h(px(240.0))
                            .overflow_y_scroll()
                            .p(px(11.0))
                            .rounded(px(9.0))
                            .bg(t.card_alt_bg)
                            .font_family("JetBrains Mono")
                            .text_size(px(11.5))
                            .line_height(px(17.0))
                            .text_color(t.fg_secondary)
                            .child(det.clone())
                    }))
                    .into_any_element();
                let footer = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        btn("modal-cancel", "Cancel", BtnVariant::Regular, false, &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.active_modal = None;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        btn(
                            "modal-confirm",
                            confirm_label.clone(),
                            if *danger {
                                BtnVariant::DangerSolid
                            } else {
                                BtnVariant::Suggested
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.active_modal = None;
                            this.execute_confirm_action(action_clone.clone(), cx);
                        })),
                    )
                    .into_any_element();
                modal_shell(title.clone(), None, 430.0, &t, body, footer)
            }
            ModalState::Info {
                title,
                subtitle,
                body,
            } => {
                let body_el = div()
                    .id("info-modal-scroll")
                    .w_full()
                    .min_w(px(0.0))
                    .max_h(px(460.0))
                    .overflow_y_scroll()
                    .p(px(13.0))
                    .rounded(px(10.0))
                    .bg(t.view_bg)
                    .border_1()
                    .border_color(t.border)
                    .font_family("JetBrains Mono")
                    .text_size(px(11.5))
                    .line_height(px(18.0))
                    .text_color(t.fg_secondary)
                    .child(body.clone())
                    .into_any_element();
                let footer = btn("info-close", "Close", BtnVariant::Suggested, false, &t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.active_modal = None;
                        cx.notify();
                    }))
                    .into_any_element();
                modal_shell(
                    title.clone(),
                    Some(subtitle.as_str()),
                    720.0,
                    &t,
                    body_el,
                    footer,
                )
            }
            ModalState::ClosurePreview { preview, boot_only } => {
                let prev_clone = preview.clone();
                let prev_cancel = preview.clone();
                let bo = *boot_only;
                let summary_body = if preview.closure_diff.trim().is_empty() {
                    "(No closure delta between running system and built configuration.)".into()
                } else {
                    preview.closure_diff.clone()
                };
                let body = div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(status_badge(
                                if bo { "Boot only" } else { "Live switch" },
                                if bo { BadgeTone::Warn } else { BadgeTone::Ok },
                                &t,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(180.0))
                                    .font_family("JetBrains Mono")
                                    .text_size(px(11.5))
                                    .text_color(t.fg_muted)
                                    .child(preview.store_path.display().to_string()),
                            ),
                    )
                    .child(
                        div()
                            .id("closure-diff-scroll")
                            .w_full()
                            .min_w(px(0.0))
                            .max_h(px(400.0))
                            .overflow_y_scroll()
                            .p(px(12.0))
                            .rounded(px(10.0))
                            .bg(t.view_bg)
                            .border_1()
                            .border_color(t.border)
                            .font_family("JetBrains Mono")
                            .text_size(px(11.5))
                            .line_height(px(17.0))
                            .text_color(t.fg_secondary)
                            .child(summary_body),
                    )
                    .into_any_element();
                let footer = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        btn(
                            "prev-cancel",
                            "Discard build",
                            BtnVariant::Regular,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cancel_closure_preview(&prev_cancel);
                            this.active_modal = None;
                            this.set_status(true, "Discarded staged closure build.", cx);
                        })),
                    )
                    .child(
                        btn(
                            "prev-activate",
                            if bo {
                                "Set boot entry"
                            } else {
                                "Activate & switch"
                            },
                            BtnVariant::Suggested,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let cfg = this.cfg.clone();
                            let p = prev_clone.clone();
                            this.active_modal = None;
                            this.run_with_progress(
                                if bo {
                                    "Setting next-boot NixOS configuration..."
                                } else {
                                    "Switching running NixOS configuration..."
                                },
                                move |progress| activate_closure(&cfg, &p, progress),
                                cx,
                            );
                        })),
                    )
                    .into_any_element();
                modal_shell(
                    "Closure build preview",
                    Some("Review the package and service changes before activation."),
                    760.0,
                    &t,
                    body,
                    footer,
                )
            }
            ModalState::CommandPalette { query } => {
                let raw_q = query.read(cx).text().to_string();
                let rows = Self::command_palette_rows(&raw_q);
                let q_ent = query.clone();
                let list_el: AnyElement = if rows.is_empty() {
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(6.0))
                        .px(px(16.0))
                        .py(px(34.0))
                        .child(
                            div()
                                .text_size(px(17.0))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(t.fg)
                                .child("No matches"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(t.fg_secondary)
                                .child("Try “updates”, “snapshot”, or “appearance”."),
                        )
                        .into_any_element()
                } else {
                    div()
                        .id("cmd-pal-scroll")
                        .w_full()
                        .min_w(px(0.0))
                        .max_h(px(360.0))
                        .overflow_y_scroll()
                        .py(px(6.0))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(6.0))
                                .text_size(px(11.0))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(t.fg_muted)
                                .child("Pages and actions"),
                        )
                        .children(rows.into_iter().enumerate().map(
                            |(ix, (title, sub, act_id, target))| {
                                let is_first = ix == 0;
                                let icon_name = target
                                    .strip_prefix("jump:")
                                    .and_then(nav_item_for)
                                    .map(|item| item.icon_name)
                                    .unwrap_or_else(|| {
                                        if target.contains("theme") {
                                            "palette"
                                        } else if target.contains("health") || target.contains("rebuild") {
                                            "activity"
                                        } else {
                                            "arrow-right"
                                        }
                                    });
                                div()
                                    .id(gpui::SharedString::from(format!("pal-row-{}", act_id)))
                                    .w_full()
                                    .min_w(px(0.0))
                                    .flex_shrink_0()
                                    .min_h(px(44.0))
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(9.0))
                                    .cursor_pointer()
                                    .when(is_first, |d| d.bg(t.accent_soft))
                                    .hover(move |s| s.bg(t.accent_soft))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.execute_palette_target(&target, cx);
                                    }))
                                    .child(
                                        div()
                                            .size(px(30.0))
                                            .flex()
                                            .flex_shrink_0()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(8.0))
                                            .bg(if is_first { t.accent_soft } else { t.card_alt_bg })
                                            .child(icon(
                                                icon_name,
                                                16.0,
                                                if is_first { t.accent } else { t.fg_muted },
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .flex()
                                            .flex_col()
                                            .gap(px(1.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(t.fg)
                                                    .child(title),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(t.fg_muted)
                                                    .child(sub),
                                            ),
                                    )
                                    .when(is_first, |d| {
                                        d.child(
                                            div()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(t.card_alt_bg)
                                                .text_size(px(10.0))
                                                .text_color(t.fg_muted)
                                                .child("Enter"),
                                        )
                                    })
                            },
                        ))
                        .into_any_element()
                };
                div()
                    .w(px(580.0))
                    .max_w_full()
                    .overflow_hidden()
                    .rounded(px(15.0))
                    .bg(t.dialog_bg)
                    .border_1()
                    .border_color(t.border)
                    .shadow_lg()
                    .p(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(div().w_full().min_w(px(0.0)).child(q_ent))
                    .child(list_el)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(12.0))
                            .px(px(9.0))
                            .pt(px(8.0))
                            .border_t_1()
                            .border_color(t.border)
                            .text_size(px(11.0))
                            .text_color(t.fg_muted)
                            .child("↑ ↓  Select")
                            .child("Enter  Open")
                            .child("Esc  Close"),
                    )
            }
            ModalState::PathPrompt {
                title,
                subtitle,
                is_save,
                input,
                target,
            } => {
                let inp_clone = input.clone();
                let tgt = *target;
                let body = div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(inp_clone.clone())
                    .into_any_element();
                let footer = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        btn("pp-cancel", "Cancel", BtnVariant::Regular, false, &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.active_modal = None;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        btn(
                            "pp-ok",
                            if *is_save { "Save" } else { "Open" },
                            BtnVariant::Suggested,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let raw = inp_clone.read(cx).text().trim().to_string();
                            this.active_modal = None;
                            if !raw.is_empty() {
                                this.handle_picked_path(tgt, PathBuf::from(raw), cx);
                            } else {
                                cx.notify();
                            }
                        })),
                    )
                    .into_any_element();
                modal_shell(
                    title.clone(),
                    Some(subtitle.as_str()),
                    500.0,
                    &t,
                    body,
                    footer,
                )
            }
        };

        let dismiss_on_backdrop = matches!(
            modal,
            ModalState::Info { .. } | ModalState::CommandPalette { .. }
        );

        let mut backdrop = div()
            .id("modal-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui::hsla(
                0.0,
                0.0,
                0.0,
                if t.is_light { 0.32 } else { 0.5 },
            ))
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    if dismiss_on_backdrop {
                        this.close_active_modal(cx);
                    }
                }),
            );
        if is_search {
            backdrop = backdrop.items_start().pt(px(70.0));
        }
        Some(
            backdrop
                .child(card.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                    }),
                ))
                .into_any_element(),
        )
    }
}
