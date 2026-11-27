//! Modal Dialog Overlays: Confirm, Info, Closure Diff Preview, Command Palette & Path Prompt.

use crate::lifecycle::{activate_closure, cancel_closure_preview};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use std::path::PathBuf;

use super::design_system::{self, badge, btn, empty_state, modal_shell, BadgeTone, BtnVariant};
use super::state::{ModalState, WorkerMsg};
use super::StrataApp;

impl StrataApp {
    pub(super) fn render_modal_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let modal = self.active_modal.as_ref()?;
        let t = self.tokens;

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
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(t.fg)
                            .child(message.clone()),
                    )
                    .children(detail.as_ref().map(|det| {
                        div()
                            .id("confirm-detail-scroll")
                            .w_full()
                            .min_w_0()
                            .max_h(px(240.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .p(px(10.0))
                            .rounded(px(6.0))
                            .bg(t.inset_bg)
                            .border_1()
                            .border_color(t.hairline)
                            .font_family("JetBrains Mono")
                            .text_size(px(11.5))
                            .text_color(t.fg_muted)
                            .child(div().w_full().min_w_0().flex_shrink_0().child(det.clone()))
                    }))
                    .into_any_element();
                let footer = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        btn("modal-cancel", "Cancel", BtnVariant::Secondary, false, &t).on_click(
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
                                BtnVariant::Danger
                            } else {
                                BtnVariant::Primary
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
                modal_shell(title.clone(), None, 540.0, &t, body, footer)
            }
            ModalState::Info {
                title,
                subtitle,
                body,
            } => {
                let body_el = div()
                    .id("info-modal-scroll")
                    .w_full()
                    .min_w_0()
                    .max_h(px(460.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .p(px(12.0))
                    .rounded(px(6.0))
                    .bg(t.inset_bg)
                    .border_1()
                    .border_color(t.hairline)
                    .font_family("JetBrains Mono")
                    .text_size(px(11.5))
                    .text_color(t.fg)
                    .child(div().w_full().min_w_0().flex_shrink_0().child(body.clone()))
                    .into_any_element();
                let footer = btn("info-close", "Close", BtnVariant::Primary, false, &t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.active_modal = None;
                        cx.notify();
                    }))
                    .into_any_element();
                modal_shell(
                    title.clone(),
                    Some(subtitle.as_str()),
                    740.0,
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
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(badge(
                                if bo { "BOOT ONLY" } else { "LIVE SWITCH" },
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
                            .min_w_0()
                            .max_h(px(400.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .p(px(10.0))
                            .rounded(px(6.0))
                            .bg(t.inset_bg)
                            .border_1()
                            .border_color(t.hairline)
                            .font_family("JetBrains Mono")
                            .text_size(px(11.5))
                            .text_color(t.fg)
                            .child(div().w_full().min_w_0().flex_shrink_0().child(summary_body)),
                    )
                    .into_any_element();
                let footer = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        btn(
                            "prev-cancel",
                            "Discard Build",
                            BtnVariant::Secondary,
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
                                "Set Boot Entry"
                            } else {
                                "Activate & Switch"
                            },
                            BtnVariant::Primary,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let cfg = this.cfg.clone();
                            let p = prev_clone.clone();
                            this.active_modal = None;
                            this.spawn_worker(
                                if bo {
                                    "Setting next-boot NixOS configuration..."
                                } else {
                                    "Switching running NixOS configuration..."
                                },
                                move |tx| {
                                    let res = activate_closure(&cfg, &p, &mut |ev| {
                                        let _ = tx.send(WorkerMsg::Progress(ev));
                                    });
                                    let _ = tx.send(match res {
                                        Ok(m) => WorkerMsg::Finished {
                                            ok: true,
                                            summary: m,
                                        },
                                        Err(e) => WorkerMsg::Finished {
                                            ok: false,
                                            summary: e,
                                        },
                                    });
                                },
                                cx,
                            );
                        })),
                    )
                    .into_any_element();
                modal_shell(
                    "Closure Build Preview & Package Diff",
                    Some(
                        "Built once before activation — review added, removed, and upgraded packages",
                    ),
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
                    empty_state(
                        "No Matching Workspaces or Actions",
                        "Try searching for overview, packages, profiles, themes, snapshots, or installer.",
                        &t,
                    )
                    .into_any_element()
                } else {
                    div()
                        .id("cmd-pal-scroll")
                        .w_full()
                        .min_w_0()
                        .max_h(px(360.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .children(rows.into_iter().take(12).enumerate().map(
                            |(ix, (title, sub, act_id, target))| {
                                let is_first = ix == 0;
                                div()
                                    .id(gpui::SharedString::from(format!("pal-row-{}", act_id)))
                                    .w_full()
                                    .min_w_0()
                                    .flex_shrink_0()
                                    .px(px(10.0))
                                    .py(px(8.0))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(if is_first {
                                        t.primary_border
                                    } else {
                                        t.hairline
                                    })
                                    .bg(if is_first { t.primary_soft } else { t.inset_bg })
                                    .cursor_pointer()
                                    .hover(move |s| {
                                        s.bg(t.primary_soft).border_color(t.primary_border)
                                    })
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.execute_palette_target(&target, cx);
                                    }))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(13.0))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(t.fg)
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(t.fg_muted)
                                                    .child(sub),
                                            )
                                            .when(is_first, |d| {
                                                d.child(
                                                    design_system::code_pill("Enter", &t)
                                                        .text_size(px(10.0)),
                                                )
                                            }),
                                    )
                            },
                        ))
                        .into_any_element()
                };
                let body = div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(q_ent)
                    .child(list_el)
                    .into_any_element();
                let footer = btn("pal-close", "Close (Esc)", BtnVariant::Secondary, false, &t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.active_modal = None;
                        cx.notify();
                    }))
                    .into_any_element();
                modal_shell(
                    "Command Palette",
                    Some("Ctrl+K · Press Enter to run the top match"),
                    560.0,
                    &t,
                    body,
                    footer,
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
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(inp_clone.clone())
                    .into_any_element();
                let footer = div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        btn("pp-cancel", "Cancel", BtnVariant::Secondary, false, &t).on_click(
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
                            BtnVariant::Primary,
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
                    540.0,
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

        Some(
            div()
                .id("modal-backdrop")
                .absolute()
                .inset_0()
                .bg(gpui::hsla(
                    0.0,
                    0.0,
                    0.0,
                    if t.is_light { 0.40 } else { 0.62 },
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
                )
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
