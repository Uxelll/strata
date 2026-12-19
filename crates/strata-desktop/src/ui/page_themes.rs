//! Workspace 9: Dual-Polarity WCAG 2.1 AAA Themes (`themes`).

use super::design_system::{
    badge, btn, code_pill, page_header, panel, panel_active, section_header, BadgeTone, BtnVariant,
};
use super::StrataApp;
use crate::theme::{
    apply_theme, current_theme_id, get_theme, theme_catalogue, ThemeMeta,
};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};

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

        let active_panel = panel(&t)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(badge("ACTIVE", BadgeTone::Ok, &t))
                    .when(is_preview_only, |d| {
                        d.child(badge(
                            format!("MANIFEST: {}", manifest_palette),
                            BadgeTone::Warn,
                            &t,
                        ))
                    })
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(t.fg)
                            .child(format!(
                                "{} ({}) · {} · contrast {}",
                                active_meta.name, active_meta.id, active_meta.mode, active_meta.contrast
                            )),
                    ),
            )
            .child(div().text_size(px(12.0)).text_color(t.fg_muted).child(
                "Apply now changes your user session. Apply and save also updates your system configuration.",
            ));

        let origin_palettes: Vec<&ThemeMeta> = theme_catalogue()
            .iter()
            .filter(|m| m.id.starts_with("origin-"))
            .collect();
        let dark_palettes: Vec<&ThemeMeta> = theme_catalogue()
            .iter()
            .filter(|m| m.mode == "dark" && !m.id.starts_with("origin-"))
            .collect();
        let light_palettes: Vec<&ThemeMeta> = theme_catalogue()
            .iter()
            .filter(|m| m.mode == "light" && !m.id.starts_with("origin-"))
            .collect();

        let render_card = |m: &'static ThemeMeta, is_active: bool, cx: &mut Context<Self>| {
            let tid = m.id;
            let swatch_bar = super::design_system::theme_preview(m);

            let card = if is_active {
                panel_active(&t)
            } else {
                panel(&t)
            };
            card.flex_1()
                .min_w(px(290.0))
                .child(swatch_bar)
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(t.fg)
                                .child(m.name),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(6.0))
                                .child(code_pill(format!("AAA {}", m.contrast), &t))
                                .when(is_active, |d| d.child(badge("ACTIVE", BadgeTone::Ok, &t))),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(t.fg_muted)
                        .child(format!("{} — {}", m.family, m.description)),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(code_pill(m.id, &t))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(8.0))
                                .child(
                                    btn(
                                        format!("thm-live-{}", m.id),
                                        "Apply now",
                                        BtnVariant::Tonal,
                                        false,
                                        &t,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.update_tokens(tid, cx);
                                            let cfg = this.cfg.clone();
                                            this.run_action(
                                                &format!(
                                                    "Syncing '{}' across desktop toolkits...",
                                                    tid
                                                ),
                                                Some(tid.to_string()),
                                                true,
                                                move || apply_theme(&cfg, tid, false),
                                                cx,
                                            );
                                        },
                                    )),
                                )
                                .child(
                                    btn(
                                        format!("thm-persist-{}", m.id),
                                        "Apply and save",
                                        BtnVariant::Primary,
                                        false,
                                        &t,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.update_tokens(tid, cx);
                                            let cfg = this.cfg.clone();
                                            this.run_action(
                                                &format!(
                                                "Persisting '{}' and syncing desktop toolkits...",
                                                tid
                                            ),
                                                Some(tid.to_string()),
                                                true,
                                                move || apply_theme(&cfg, tid, true),
                                                cx,
                                            );
                                        },
                                    )),
                                ),
                        ),
                )
        };

        let origin_sec = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(section_header(
                "Origin",
                Some("Stone for a dark desktop or Linen for a light one."),
                Some(code_pill(format!("{} signature", origin_palettes.len()), &t).into_any_element()),
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(12.0))
                    .children(
                        origin_palettes
                            .into_iter()
                            .map(|m| render_card(m, m.id == active_id, cx)),
                    ),
            );

        let dark_sec = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(section_header(
                "Dark themes",
                Some("Deep backgrounds with bright accents for low light."),
                Some(code_pill(format!("{} themes", dark_palettes.len()), &t).into_any_element()),
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(12.0))
                    .children(
                        dark_palettes
                            .into_iter()
                            .map(|m| render_card(m, m.id == active_id, cx)),
                    ),
            );

        let light_sec = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(section_header(
                "Light themes",
                Some("Paper, sage and clay backgrounds for bright rooms."),
                Some(code_pill(format!("{} themes", light_palettes.len()), &t).into_any_element()),
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(12.0))
                    .children(light_palettes.into_iter().map(|m| render_card(m, m.id == active_id, cx))),
            );

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "Themes",
                "Choose a palette for your desktop and supported apps.",
                None,
                &t,
            ))
            .child(active_panel)
            .child(origin_sec)
            .child(dark_sec)
            .child(light_sec)
            .into_any_element()
    }
}
