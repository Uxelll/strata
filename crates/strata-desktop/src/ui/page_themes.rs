//! Appearance (`themes`): neutral Adwaita surfaces with a palette accent.

use super::design_system::{
    icon, section_title, segment, segmented_bar, theme_preview, BadgeTone, BtnVariant,
};
use super::design_system::{btn, status_text};
use super::StrataApp;
use crate::theme::{apply_theme, current_theme_id, get_theme, theme_catalogue, ThemeMeta};
use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, Window};

impl StrataApp {
    pub(super) fn render_page_themes(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let active_id = self.active_theme_id.clone();
        let active_meta = get_theme(&active_id);
        let manifest_palette = self
            .cached_shell
            .as_ref()
            .map(|s| s.status.palette.clone())
            .unwrap_or_else(|| current_theme_id(&self.cfg));
        let is_preview_only = active_id != manifest_palette;

        let style_bar = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(14.0))
            .p(px(12.0))
            .px(px(14.0))
            .rounded(px(12.0))
            .bg(t.card_bg)
            .border_1()
            .border_color(t.border)
            .shadow_xs()
            .child(
                div()
                    .flex_1()
                    .min_w(px(200.0))
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Style"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.fg_muted)
                            .child("Choose a light or dark appearance for the desktop"),
                    ),
            )
            .child(
                segmented_bar(&t)
                    .child(
                        segment("appearance-light", "Light", active_meta.mode == "light", &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_tokens("origin-linen", cx);
                            })),
                    )
                    .child(
                        segment("appearance-dark", "Dark", active_meta.mode == "dark", &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_tokens("origin-stone", cx);
                            })),
                    ),
            );

        let origin: Vec<&'static ThemeMeta> = theme_catalogue()
            .iter()
            .filter(|m| m.id.starts_with("origin-"))
            .collect();
        let others: Vec<&'static ThemeMeta> = theme_catalogue()
            .iter()
            .filter(|m| !m.id.starts_with("origin-"))
            .collect();

        let render_card = |m: &'static ThemeMeta, cx: &mut Context<Self>| {
            let tid = m.id;
            let selected = m.id == active_id;
            let fg_muted = t.fg_muted;
            div()
                .id(gpui::SharedString::from(format!("thm-card-{}", m.id)))
                .flex_1()
                .min_w(px(270.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .p(px(8.0))
                .rounded(px(12.0))
                .bg(t.card_bg)
                .border_1()
                .border_color(if selected { t.accent } else { t.border })
                .shadow_xs()
                .cursor_pointer()
                .when(selected, |d| d.bg(t.accent_softer))
                .hover(move |s| s.border_color(t.accent_border))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.update_tokens(tid, cx);
                }))
                .child(theme_preview(m))
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(2.0))
                        .pb(px(2.0))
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
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.fg)
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .child(m.name),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(fg_muted)
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .child(format!(
                                            "{} · {}",
                                            if m.mode == "light" { "Light" } else { "Dark" },
                                            m.family
                                        )),
                                ),
                        )
                        .when(selected, |d| {
                            d.child(
                                div()
                                    .size(px(18.0))
                                    .flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(999.0))
                                    .bg(t.accent)
                                    .child(icon("check", 11.0, t.accent_fg)),
                            )
                        }),
                )
        };

        let origin_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "StrataOS Origin",
                Some("Signature themes for the default desktop"),
                None,
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(12.0))
                    .children(origin.into_iter().map(|m| render_card(m, cx))),
            );

        let more_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "More palettes",
                Some("Each palette pairs a calm surface with an accent color"),
                None,
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(12.0))
                    .children(others.into_iter().map(|m| render_card(m, cx))),
            );

        let save_now = {
            let tid = active_id.clone();
            let cfg = self.cfg.clone();
            btn("thm-apply-save", "Apply & save", BtnVariant::Suggested, false, &t).on_click(
                cx.listener(move |this, _, _, cx| {
                    let cfg = cfg.clone();
                    let tid = tid.clone();
                    this.run_action(
                        &format!("Persisting '{}' and syncing desktop toolkits...", tid),
                        Some(tid.clone()),
                        true,
                        move || apply_theme(&cfg, &tid, true),
                        cx,
                    );
                }),
            )
        };
        let apply_now = {
            let tid = active_id.clone();
            let cfg = self.cfg.clone();
            btn("thm-apply-live", "Apply now", BtnVariant::Flat, false, &t).on_click(
                cx.listener(move |this, _, _, cx| {
                    let cfg = cfg.clone();
                    let tid = tid.clone();
                    this.run_action(
                        &format!("Syncing '{}' across desktop toolkits...", tid),
                        Some(tid.clone()),
                        true,
                        move || apply_theme(&cfg, &tid, false),
                        cx,
                    );
                }),
            )
        };

        let action_bar = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(10.0))
            .pb(px(14.0))
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .flex_1()
                    .min_w(px(200.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.fg)
                            .child(active_meta.name),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.fg_muted)
                            .child(format!(
                                "{} · Contrast {} · Preview updates live",
                                if active_meta.mode == "light" { "Light" } else { "Dark" },
                                active_meta.contrast
                            )),
                    )
                    .when(is_preview_only, |d| {
                        d.child(status_text(
                            "info",
                            "Preview only — not yet saved to configuration",
                            BadgeTone::Warn,
                            &t,
                        ))
                    }),
            )
            .child(apply_now)
            .child(save_now);

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(22.0))
            .child(style_bar)
            .child(action_bar)
            .child(origin_section)
            .child(more_section)
            .into_any_element()
    }
}
