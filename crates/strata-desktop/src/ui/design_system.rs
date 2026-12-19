//! StrataOS GPUI Design System — Shared controls and responsive layouts.
//!
//! Centralizes typography, spacing, border radiuses, surfaces, dual-polarity theme
//! tokens, badges, cards, switches, checkboxes, number steppers, dropdowns, tabs,
//! progress bars, empty/loading/error states, and modal overlays.
//!
//! All flex containers enforce `min_w_0()` and overflow guards so text wraps cleanly
//! inside cards and never bleeds past container or window boundaries at any resolution.

use crate::theme::{DesignTokens, R_LG, R_MD, R_SM, SP_LG, SP_MD, SP_SM, SP_XS};
use gpui::{div, prelude::*, px, AnyElement, App, Div, ElementId, SharedString, Stateful, Window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Ok,
    Warn,
    Err,
    Info,
    Muted,
}

impl BadgeTone {
    pub fn from_status(s: &str) -> Self {
        match s {
            "ok" | "active" => Self::Ok,
            "warn" | "warning" => Self::Warn,
            "fail" | "err" | "error" => Self::Err,
            "info" | "primary" => Self::Info,
            _ => Self::Muted,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtnVariant {
    Primary,
    Tonal,
    Danger,
    Secondary,
    ChipActive,
    ChipIdle,
}

pub fn btn(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    variant: BtnVariant,
    disabled: bool,
    t: &DesignTokens,
) -> Stateful<Div> {
    let (bg, fg, border, hover_bg) = match variant {
        BtnVariant::Primary => (t.primary, t.fg_on_primary, t.primary, t.primary_solid_hover),
        BtnVariant::Tonal => (t.primary_soft, t.primary, t.primary_border, t.primary_hover),
        BtnVariant::Danger => (t.err_bg, t.err_fg, t.err_border, t.err_hover),
        BtnVariant::Secondary => (t.surface_alt, t.fg, t.hairline_strong, t.hover_wash),
        BtnVariant::ChipActive => (t.primary, t.fg_on_primary, t.primary, t.primary_solid_hover),
        BtnVariant::ChipIdle => (t.panel_bg, t.fg, t.hairline_strong, t.hover_wash),
    };

    let is_chip = matches!(variant, BtnVariant::ChipActive | BtnVariant::ChipIdle);
    let mut d = div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .px(px(if is_chip { 13.0 } else { 16.0 }))
        .py(px(if is_chip { 6.0 } else { 8.0 }))
        .min_h(px(if is_chip { 32.0 } else { 38.0 }))
        .rounded(px(if is_chip { 999.0 } else { R_MD }))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(if disabled { t.fg_muted } else { fg })
        .text_size(px(if is_chip { 12.5 } else { 13.5 }))
        .font_weight(if matches!(variant, BtnVariant::Primary) {
            gpui::FontWeight::BOLD
        } else {
            gpui::FontWeight::SEMIBOLD
        })
        .child(label.into());

    if disabled {
        d = d.bg(t.surface_alt).border_color(t.hairline).opacity(0.78);
    } else {
        d = d.cursor_pointer().hover(move |s| s.bg(hover_bg));
    }
    d
}

/// Interactive button that only attaches its click handler when `!disabled`,
/// ensuring disabled buttons can never accidentally trigger actions.
pub fn btn_click<F>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    variant: BtnVariant,
    disabled: bool,
    t: &DesignTokens,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    let el = btn(id, label, variant, disabled, t);
    if disabled {
        el
    } else {
        el.on_click(on_click)
    }
}

pub fn icon_btn(
    id: impl Into<SharedString>,
    glyph: impl Into<SharedString>,
    t: &DesignTokens,
) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(34.0))
        .rounded(px(R_MD))
        .border_1()
        .border_color(t.hairline)
        .bg(t.inset_bg)
        .text_color(t.fg)
        .text_size(px(13.0))
        .cursor_pointer()
        .hover({
            let hw = t.hover_wash;
            let hs = t.hairline_strong;
            move |s| s.bg(hw).border_color(hs)
        })
        .child(glyph.into())
}

pub fn panel(t: &DesignTokens) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(SP_MD))
        .p(px(SP_LG))
        .rounded(px(R_LG))
        .bg(t.panel_bg)
        .border_1()
        .border_color(t.hairline)
}

pub fn panel_active(t: &DesignTokens) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(SP_MD))
        .p(px(SP_LG))
        .rounded(px(R_LG))
        .bg(t.panel_bg)
        .border_1()
        .border_color(t.primary)
}

pub fn inset_box(t: &DesignTokens) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .px(px(SP_MD))
        .py(px(10.0))
        .rounded(px(R_MD))
        .bg(t.inset_bg)
        .border_1()
        .border_color(t.hairline)
}

pub fn list_row(t: &DesignTokens) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .py(px(12.0))
        .border_b_1()
        .border_color(t.hairline)
}

pub fn callout(
    tone: BadgeTone,
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    right_slot: Option<AnyElement>,
    t: &DesignTokens,
) -> Div {
    let (bg, border, fg) = match tone {
        BadgeTone::Ok => (t.ok_bg, t.ok_border, t.ok_fg),
        BadgeTone::Warn => (t.warn_bg, t.warn_border, t.warn_fg),
        BadgeTone::Err => (t.err_bg, t.err_border, t.err_fg),
        BadgeTone::Info => (t.primary_soft, t.primary_border, t.primary),
        BadgeTone::Muted => (t.inset_bg, t.hairline_strong, t.fg_muted),
    };

    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(SP_XS))
        .px(px(SP_MD))
        .py(px(11.0))
        .rounded(px(R_LG))
        .bg(bg)
        .border_1()
        .border_color(border)
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(SP_SM))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(180.0))
                        .text_size(px(14.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(fg)
                        .child(title.into()),
                )
                .children(right_slot),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_size(px(13.0))
                .line_height(px(21.0))
                .text_color(t.fg)
                .child(body.into()),
        )
}

pub fn badge(label: impl Into<SharedString>, tone: BadgeTone, t: &DesignTokens) -> Div {
    let (bg, fg, border) = match tone {
        BadgeTone::Ok => (t.ok_bg, t.ok_fg, t.ok_border),
        BadgeTone::Warn => (t.warn_bg, t.warn_fg, t.warn_border),
        BadgeTone::Err => (t.err_bg, t.err_fg, t.err_border),
        BadgeTone::Info => (t.primary_soft, t.primary, t.primary_border),
        BadgeTone::Muted => (t.surface_alt, t.fg_muted, t.hairline),
    };
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .whitespace_nowrap()
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(999.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(11.0))
        .line_height(px(14.0))
        .font_weight(gpui::FontWeight::BOLD)
        .child(label.into())
}

pub fn code_pill(text: impl Into<SharedString>, t: &DesignTokens) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .whitespace_nowrap()
        .px(px(8.0))
        .py(px(2.5))
        .rounded(px(R_SM))
        .bg(t.surface_alt)
        .border_1()
        .border_color(t.hairline)
        .text_color(t.fg)
        .font_family("JetBrains Mono")
        .text_size(px(13.0))
        .line_height(px(19.0))
        .child(text.into())
}

pub fn page_header(
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    right_slot: Option<AnyElement>,
    t: &DesignTokens,
) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(SP_MD))
        .py(px(6.0))
        .child(
            div()
                .flex_1()
                .min_w(px(240.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(27.0))
                        .line_height(px(34.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(t.fg)
                        .child(title.into()),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(14.0))
                        .line_height(px(21.0))
                        .text_color(t.fg_muted)
                        .child(subtitle.into()),
                ),
        )
        .children(right_slot)
}

pub fn section_header(
    title: impl Into<SharedString>,
    subtitle: Option<&str>,
    right_slot: Option<AnyElement>,
    t: &DesignTokens,
) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(SP_SM))
        .child(
            div()
                .flex_1()
                .min_w(px(180.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(16.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(t.fg)
                        .child(title.into()),
                )
                .children(subtitle.map(|s| {
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(13.0))
                        .line_height(px(19.0))
                        .text_color(t.fg_muted)
                        .child(s.to_string())
                })),
        )
        .children(right_slot)
}

pub fn eyebrow(text: impl Into<SharedString>, t: &DesignTokens) -> Div {
    div()
        .w_full()
        .min_w_0()
        .text_size(px(11.0))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(t.fg_muted)
        .child(text.into())
}

pub fn metric_tile(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    sub: impl Into<SharedString>,
    tone: BadgeTone,
    t: &DesignTokens,
) -> Div {
    let indicator = match tone {
        BadgeTone::Ok => t.ok_fg,
        BadgeTone::Warn => t.warn_fg,
        BadgeTone::Err => t.err_fg,
        BadgeTone::Info => t.primary,
        BadgeTone::Muted => t.hairline_strong,
    };

    div()
        .flex_1()
        .min_w(px(175.0))
        .flex()
        .flex_col()
        .rounded(px(R_LG))
        .bg(t.panel_bg)
        .border_1()
        .border_color(t.hairline)
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .p(px(16.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(div().size(px(8.0)).flex_shrink_0().rounded(px(999.0)).bg(indicator))
                        .child(eyebrow(label, t)),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(20.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(t.fg)
                        .child(value.into()),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(13.0))
                        .line_height(px(19.0))
                        .text_color(t.fg_muted)
                        .child(sub.into()),
                ),
        )
}

pub fn kv_row(label: impl Into<SharedString>, control: AnyElement, t: &DesignTokens) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(SP_SM))
        .min_h(px(40.0))
        .child(
            div()
                .w(px(152.0))
                .flex_shrink_0()
                .text_size(px(14.0))
                .text_color(t.fg_muted)
                .child(label.into()),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(170.0))
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_end()
                .child(control),
        )
}

pub fn progress_bar(fraction: f32, pct_override_tone: Option<u8>, t: &DesignTokens) -> Div {
    let f = fraction.clamp(0.0, 1.0);
    let fill_col = match pct_override_tone {
        Some(p) if p >= 90 => t.err_fg,
        Some(p) if p >= 75 => t.warn_fg,
        _ => t.primary,
    };
    div()
        .w_full()
        .h(px(8.0))
        .rounded(px(999.0))
        .bg(t.surface_alt)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui::relative(f))
                .rounded(px(999.0))
                .bg(fill_col),
        )
}

pub fn toggle_switch<F>(
    id: impl Into<SharedString>,
    checked: bool,
    t: &DesignTokens,
    on_toggle: F,
) -> Stateful<Div>
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    let track_bg = if checked { t.primary } else { t.surface_alt };
    let hover_bg = if checked {
        t.primary_solid_hover
    } else {
        t.hover_wash
    };
    let border = if checked {
        t.primary
    } else {
        t.hairline_strong
    };
    let knob_bg = if checked { t.fg_on_primary } else { t.fg };

    div()
        .id(ElementId::Name(id.into()))
        .flex_shrink_0()
        .w(px(46.0))
        .h(px(26.0))
        .p(px(2.0))
        .rounded(px(999.0))
        .bg(track_bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_end()
        .when(!checked, |d| d.justify_start())
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(on_toggle)
        .child(div().size(px(20.0)).rounded(px(999.0)).bg(knob_bg))
}

pub fn checkbox<F>(
    id: impl Into<SharedString>,
    checked: bool,
    label: impl Into<SharedString>,
    t: &DesignTokens,
    on_toggle: F,
) -> Stateful<Div>
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    let lbl: SharedString = label.into();
    let has_label = !lbl.is_empty();
    div()
        .id(ElementId::Name(id.into()))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SP_SM))
        .cursor_pointer()
        .on_click(on_toggle)
        .child(
            div()
                .flex_shrink_0()
                .size(px(16.0))
                .rounded(px(R_SM))
                .bg(if checked { t.primary } else { t.inset_bg })
                .border_1()
                .border_color(if checked {
                    t.primary
                } else {
                    t.hairline_strong
                })
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.fg_on_primary)
                .text_size(px(11.0))
                .font_weight(gpui::FontWeight::BOLD)
                .child(if checked { "✓" } else { "" }),
        )
        .when(has_label, |d| {
            d.child(
                div()
                    .text_size(px(14.0))
                    .line_height(px(17.0))
                    .text_color(t.fg)
                    .child(lbl),
            )
        })
}

pub fn number_stepper<FD, FI>(
    id_prefix: &str,
    value: i64,
    suffix: &str,
    t: &DesignTokens,
    on_dec: FD,
    on_inc: FI,
) -> Div
where
    FD: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    FI: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    let val_str = if suffix.is_empty() {
        format!("{}", value)
    } else {
        format!("{} {}", value, suffix)
    };
    div()
        .flex()
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(
            btn(
                format!("{}-dec", id_prefix),
                "−",
                BtnVariant::Secondary,
                false,
                t,
            )
            .px(px(9.0))
            .on_click(on_dec),
        )
        .child(code_pill(val_str, t).min_w(px(62.0)).justify_center())
        .child(
            btn(
                format!("{}-inc", id_prefix),
                "+",
                BtnVariant::Secondary,
                false,
                t,
            )
            .px(px(9.0))
            .on_click(on_inc),
        )
}

pub fn empty_state(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    t: &DesignTokens,
) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .p(px(22.0))
        .rounded(px(R_LG))
        .bg(t.inset_bg)
        .border_1()
        .border_color(t.hairline)
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_center()
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(t.fg)
                .child(title.into()),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_size(px(13.0))
                .line_height(px(17.0))
                .text_color(t.fg_muted)
                .text_center()
                .child(detail.into()),
        )
}

pub fn loading_state(msg: impl Into<SharedString>, t: &DesignTokens) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SP_SM))
        .p(px(SP_MD))
        .rounded(px(R_MD))
        .bg(t.primary_soft)
        .border_1()
        .border_color(t.primary_border)
        .child(badge("In progress", BadgeTone::Info, t))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.0))
                .text_color(t.fg)
                .child(msg.into()),
        )
}

pub fn split_two_col(left: AnyElement, right: AnyElement) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap(px(SP_LG))
        .child(
            div()
                .flex_1()
                .min_w(px(342.0))
                .flex()
                .flex_col()
                .child(left),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(342.0))
                .flex()
                .flex_col()
                .child(right),
        )
}

pub fn modal_shell(
    title: impl Into<SharedString>,
    subtitle: Option<&str>,
    width_px: f32,
    t: &DesignTokens,
    body: AnyElement,
    footer: AnyElement,
) -> Div {
    div()
        .w(px(width_px))
        .max_w_full()
        .max_h(gpui::relative(0.88))
        .overflow_hidden()
        .flex()
        .flex_col()
        .gap(px(SP_MD))
        .p(px(22.0))
        .rounded(px(R_LG))
        .bg(t.panel_bg)
        .border_1()
        .border_color(t.hairline_strong)
        .shadow_lg()
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .pb(px(10.0))
                .border_b_1()
                .border_color(t.hairline)
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(16.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(t.fg)
                        .child(title.into()),
                )
                .children(subtitle.map(|s| {
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(13.0))
                        .text_color(t.fg_muted)
                        .child(s.to_string())
                })),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .w_full()
                .flex()
                .flex_col()
                .child(body),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex_shrink_0()
                .pt(px(10.0))
                .border_t_1()
                .border_color(t.hairline)
                .flex()
                .flex_row()
                .flex_wrap()
                .justify_end()
                .gap(px(SP_SM))
                .child(footer),
        )
}

/// Preview the actual palette on a miniature window without changing the session.
pub fn theme_preview(theme: &crate::theme::ThemeMeta) -> Div {
    let colors = crate::theme::tokens_for_theme(theme);
    div()
        .w_full()
        .h(px(112.0))
        .flex_shrink_0()
        .rounded(px(R_MD))
        .bg(colors.bg)
        .border_1()
        .border_color(colors.hairline_strong)
        .p(px(14.0))
        .flex()
        .gap(px(12.0))
        .child(
            div()
                .w(px(58.0))
                .rounded(px(R_MD))
                .bg(colors.panel_bg)
                .p(px(9.0))
                .flex()
                .flex_col()
                .gap(px(9.0))
                .children([36.0, 25.0, 32.0, 20.0].into_iter().enumerate().map(|(i, w)| {
                    div()
                        .w(px(w))
                        .h(px(6.0))
                        .rounded(px(3.0))
                        .bg(if i == 0 { colors.primary } else { colors.hairline_strong })
                })),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_start()
                .justify_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(17.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(colors.fg)
                        .child(theme.name),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(colors.fg_muted)
                        .child("Aa Bb Cc  0123456789"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .child(div().w(px(32.0)).h(px(12.0)).rounded(px(3.0)).bg(colors.primary))
                        .children(theme.swatches.into_iter().map(|hex| {
                            div()
                                .w(px(12.0))
                                .h(px(12.0))
                                .rounded(px(6.0))
                                .bg(crate::theme::hex_color(hex))
                        })),
                ),
        )
}

pub fn generation_label(link: &str) -> &str {
    link.strip_prefix("system-")
        .and_then(|name| name.strip_suffix("-link"))
        .unwrap_or(link)
}

pub fn separator(t: &DesignTokens) -> Div {
    div().w_full().h(px(1.0)).flex_shrink_0().bg(t.hairline)
}
