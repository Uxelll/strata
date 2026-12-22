//! GNOME HIG–inspired presentation kit for the GPUI Control Center.
//!
//! All screens compose their layout from these semantic primitives: neutral
//! Adwaita-style surfaces, accent-colored actions, boxed preference groups,
//! quiet status labels, dialogs, and symbolic icons embedded in the binary.

use crate::theme::{DesignTokens, ThemeMeta};
use gpui::{
    div, prelude::*, px, AnyElement, App, Div, ElementId, Hsla, IntoElement, SharedString,
    Stateful, Svg, Window,
};

pub const RADIUS_SM: f32 = 7.0;
pub const RADIUS_MD: f32 = 10.0;
pub const RADIUS_LG: f32 = 12.0;
pub const RADIUS_DIALOG: f32 = 15.0;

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
            "ok" | "active" | "passed" => Self::Ok,
            "warn" | "warning" => Self::Warn,
            "fail" | "err" | "error" | "failed" => Self::Err,
            "info" | "primary" => Self::Info,
            _ => Self::Muted,
        }
    }
}

pub fn tone_colors(tone: BadgeTone, t: &DesignTokens) -> (Hsla, Hsla, Hsla) {
    match tone {
        BadgeTone::Ok => (t.success, t.success_soft, hex_alpha_hsla(t.success, 0.32)),
        BadgeTone::Warn => (t.warning, t.warning_soft, hex_alpha_hsla(t.warning, 0.32)),
        BadgeTone::Err => (t.error, t.error_soft, hex_alpha_hsla(t.error, 0.34)),
        BadgeTone::Info => (t.accent, t.accent_soft, t.accent_border),
        BadgeTone::Muted => (t.fg_muted, t.card_alt_bg, t.border),
    }
}

fn hex_alpha_hsla(color: Hsla, alpha: f32) -> Hsla {
    gpui::hsla(color.h, color.s, color.l, alpha)
}

pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    gpui::svg()
        .path(SharedString::from(format!("icons/{}.svg", name)))
        .size(px(size))
        .text_color(color)
}

pub(super) fn strata_mark(t: &DesignTokens) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.3))
        .w(px(17.0))
        .flex_none()
        .child(div().w(px(17.0)).h(px(3.0)).rounded(px(1.5)).bg(t.accent))
        .child(div().w(px(12.5)).h(px(3.0)).rounded(px(1.5)).bg(t.accent))
        .child(div().w(px(8.0)).h(px(3.0)).rounded(px(1.5)).bg(t.accent))
}

pub fn icon_btn_icon(
    id: impl Into<SharedString>,
    icon_name: &str,
    t: &DesignTokens,
) -> Stateful<Div> {
    let tint = t.fg_secondary;
    let hover = t.hover;
    let active = t.active;
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(34.0))
        .rounded(px(999.0))
        .cursor_pointer()
        .text_color(tint)
        .hover(move |s| s.bg(hover).text_color(tint))
        .active(move |s| s.bg(active))
        .child(icon(icon_name, 17.0, tint))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtnVariant {
    Suggested,
    Regular,
    Flat,
    Danger,
    DangerSolid,
}

pub fn btn(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    variant: BtnVariant,
    disabled: bool,
    t: &DesignTokens,
) -> Stateful<Div> {
    let (bg, fg, border) = match variant {
        BtnVariant::Suggested => (t.accent, t.accent_fg, t.accent),
        BtnVariant::Danger => (t.error_soft, t.error, hex_alpha_hsla(t.error, 0.25)),
        BtnVariant::DangerSolid => (t.error, t.accent_fg, t.error),
        BtnVariant::Regular => (t.card_bg, t.fg, t.border_strong),
        BtnVariant::Flat => (
            gpui::hsla(0.0, 0.0, 0.0, 0.0),
            t.fg_secondary,
            gpui::hsla(0.0, 0.0, 0.0, 0.0),
        ),
    };
    let hover_bg = match variant {
        BtnVariant::Suggested => t.accent_hover,
        BtnVariant::Danger => hex_alpha_hsla(t.error, 0.24),
        BtnVariant::DangerSolid => t.error,
        BtnVariant::Regular | BtnVariant::Flat => t.hover,
    };
    let weight = match variant {
        BtnVariant::Suggested | BtnVariant::DangerSolid => gpui::FontWeight::BOLD,
        _ => gpui::FontWeight::SEMIBOLD,
    };
    let mut d = div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .whitespace_nowrap()
        .px(px(14.0))
        .py(px(7.0))
        .min_h(px(34.0))
        .rounded(px(RADIUS_SM))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(12.5))
        .font_weight(weight)
        .child(label.into());
    if disabled {
        d = d.opacity(0.48);
    } else {
        d = d.cursor_pointer().hover(move |s| s.bg(hover_bg));
    }
    d
}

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

pub fn segmented_bar(t: &DesignTokens) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(2.0))
        .p(px(3.0))
        .rounded(px(RADIUS_MD))
        .bg(t.card_alt_bg)
        .border_1()
        .border_color(t.border)
}

pub fn segment(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
    t: &DesignTokens,
) -> Stateful<Div> {
    let fg = if active { t.fg } else { t.fg_muted };
    let hover = t.hover;
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .px(px(13.0))
        .py(px(5.0))
        .min_h(px(28.0))
        .whitespace_nowrap()
        .rounded(px(RADIUS_SM))
        .bg(if active {
            t.card_bg
        } else {
            gpui::hsla(0.0, 0.0, 0.0, 0.0)
        })
        .text_color(fg)
        .text_size(px(12.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .cursor_pointer()
        .when(active, |d| d.shadow_xs())
        .hover(move |s| s.text_color(t.fg).bg(if active { t.card_bg } else { hover }))
        .child(label.into())
}

pub fn vstack(gap: f32) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(gap))
}

pub fn hstack(gap: f32) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(gap))
}

/// Boxed preference-group surface used for lists and grouped rows.
pub fn card(t: &DesignTokens) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .rounded(px(RADIUS_LG))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.border)
        .overflow_hidden()
        .shadow_xs()
}

pub fn rows_card<E: IntoElement>(t: &DesignTokens, rows: Vec<E>) -> Div {
    card(t).children(rows.into_iter().enumerate().map(|(ix, row)| {
        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(row)
            .when(ix > 0, |d| d.border_t_1().border_color(t.border))
    }))
}

pub fn row(t: &DesignTokens) -> Div {
    let _ = t;
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .px(px(14.0))
        .py(px(10.0))
        .min_h(px(52.0))
}

pub fn clickable_row(id: impl Into<SharedString>, t: &DesignTokens) -> Stateful<Div> {
    let hover = t.hover;
    row(t)
        .id(ElementId::Name(id.into()))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
}

pub fn row_icon(icon_name: &str, tone: BadgeTone, t: &DesignTokens) -> Div {
    let (fg, bg, _) = tone_colors(tone, t);
    div()
        .size(px(34.0))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(px(9.0))
        .bg(bg)
        .text_color(fg)
        .child(icon(icon_name, 18.0, fg))
}

pub fn row_text(
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    t: &DesignTokens,
) -> Div {
    let sub: SharedString = subtitle.into();
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_size(px(13.5))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.fg)
                .child(title.into()),
        )
        .when(!sub.is_empty(), |d| {
            d.child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(12.0))
                    .line_height(px(16.5))
                    .text_color(t.fg_muted)
                    .child(sub),
            )
        })
}

pub fn section_title(
    title: impl Into<SharedString>,
    subtitle: Option<&str>,
    right: Option<AnyElement>,
    t: &DesignTokens,
) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_end()
        .justify_between()
        .gap(px(10.0))
        .px(px(4.0))
        .pb(px(8.0))
        .pt(px(10.0))
        .child(
            div()
                .flex_1()
                .min_w(px(180.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(t.fg)
                        .child(title.into()),
                )
                .children(subtitle.map(|s| {
                    div()
                        .text_size(px(12.0))
                        .line_height(px(16.5))
                        .text_color(t.fg_muted)
                        .child(s.to_string())
                })),
        )
        .children(right)
}

pub fn status_card(
    icon_name: &str,
    tone: BadgeTone,
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    actions: Option<AnyElement>,
    t: &DesignTokens,
) -> Div {
    let (fg, bg, _) = tone_colors(tone, t);
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(16.0))
        .p(px(20.0))
        .rounded(px(14.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.border)
        .shadow_xs()
        .child(
            div()
                .size(px(48.0))
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(14.0))
                .bg(bg)
                .text_color(fg)
                .child(icon(icon_name, 25.0, fg)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(220.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(16.5))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(t.fg)
                        .child(title.into()),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(12.5))
                        .line_height(px(18.0))
                        .text_color(t.fg_muted)
                        .child(body.into()),
                ),
        )
        .children(actions.map(|a| {
            div()
                .flex()
                .flex_shrink_0()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(a)
        }))
}

pub fn notice(
    tone: BadgeTone,
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    right: Option<AnyElement>,
    t: &DesignTokens,
) -> Div {
    let (fg, bg, border) = tone_colors(tone, t);
    let title: SharedString = title.into();
    let body: SharedString = body.into();
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(10.0))
        .px(px(13.0))
        .py(px(11.0))
        .rounded(px(RADIUS_MD))
        .bg(bg)
        .border_1()
        .border_color(border)
        .child(
            div()
                .flex_shrink_0()
                .mt(px(1.0))
                .child(icon(
                    match tone {
                        BadgeTone::Err => "alert",
                        BadgeTone::Ok => "check-circle",
                        _ => "info",
                    },
                    16.0,
                    fg,
                )),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .when(!title.is_empty(), |d| {
                    d.child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(t.fg)
                            .child(title.clone()),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(t.fg_secondary)
                        .child(body),
                ),
        )
        .children(right)
}

pub fn choice_card(
    id: impl Into<SharedString>,
    selected: bool,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    t: &DesignTokens,
) -> Stateful<Div> {
    let hover = t.hover;
    div()
        .id(ElementId::Name(id.into()))
        .w_full()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .p(px(13.0))
        .rounded(px(RADIUS_LG))
        .bg(if selected { t.accent_softer } else { t.card_bg })
        .border_1()
        .border_color(if selected { t.accent } else { t.border })
        .cursor_pointer()
        .hover(move |s| {
            s.bg(if selected {
                t.accent_softer
            } else {
                hover
            })
        })
        .child(
            div()
                .size(px(18.0))
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(999.0))
                .bg(if selected { t.accent } else { t.view_bg })
                .border_1()
                .border_color(if selected { t.accent } else { t.border_strong })
                .when(selected, |d| {
                    d.child(div().size(px(6.0)).rounded(px(999.0)).bg(t.accent_fg))
                }),
        )
        .child(row_text(title, subtitle, t))
}

pub fn status_badge(
    label: impl Into<SharedString>,
    tone: BadgeTone,
    t: &DesignTokens,
) -> Div {
    let (fg, bg, border) = tone_colors(tone, t);
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .whitespace_nowrap()
        .px(px(7.0))
        .py(px(1.5))
        .rounded(px(999.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(10.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(label.into())
}

pub fn status_text(
    icon_name: &str,
    label: impl Into<SharedString>,
    tone: BadgeTone,
    t: &DesignTokens,
) -> Div {
    let (fg, _, _) = tone_colors(tone, t);
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(4.0))
        .text_color(fg)
        .text_size(px(12.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(icon(icon_name, 14.0, fg))
        .child(label.into())
}

pub fn code_inline(text: impl Into<SharedString>, t: &DesignTokens) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .px(px(5.0))
        .py(px(1.5))
        .rounded(px(5.0))
        .bg(t.card_alt_bg)
        .text_color(t.fg_secondary)
        .font_family("JetBrains Mono")
        .text_size(px(11.0))
        .child(text.into())
}

pub fn switch<F>(
    id: impl Into<SharedString>,
    checked: bool,
    t: &DesignTokens,
    on_toggle: F,
) -> Stateful<Div>
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    let track = if checked { t.accent } else { t.border_strong };
    let hover = if checked { t.accent_hover } else { t.hover };
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_shrink_0()
        .items_center()
        .w(px(44.0))
        .h(px(24.0))
        .p(px(3.0))
        .rounded(px(999.0))
        .bg(track)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .when(checked, |d| d.justify_end())
        .child(
            div()
                .size(px(18.0))
                .rounded(px(999.0))
                .bg(gpui::rgb(0xffffff))
                .shadow_xs(),
        )
        .on_click(on_toggle)
}

pub fn checkbox_row<F>(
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
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .cursor_pointer()
        .on_click(on_toggle)
        .child(
            div()
                .size(px(18.0))
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(5.0))
                .bg(if checked { t.accent } else { t.view_bg })
                .border_1()
                .border_color(if checked { t.accent } else { t.border_strong })
                .when(checked, |d| {
                    d.child(icon("check", 12.0, t.accent_fg))
                }),
        )
        .when(!lbl.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(13.0))
                    .text_color(t.fg)
                    .child(lbl),
            )
        })
}

pub fn stepper<FD, FI>(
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
        .gap(px(5.0))
        .child(
            btn(format!("{}-dec", id_prefix), "−", BtnVariant::Regular, false, t)
                .px(px(9.0))
                .on_click(on_dec),
        )
        .child(
            div()
                .min_w(px(58.0))
                .flex()
                .justify_center()
                .text_size(px(12.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(t.fg)
                .child(val_str),
        )
        .child(
            btn(format!("{}-inc", id_prefix), "+", BtnVariant::Regular, false, t)
                .px(px(9.0))
                .on_click(on_inc),
        )
}

pub fn progress_bar(fraction: f32, pct_override: Option<u8>, t: &DesignTokens) -> Div {
    let f = fraction.clamp(0.0, 1.0);
    let fill_col = match pct_override {
        Some(p) if p >= 90 => t.error,
        Some(p) if p >= 75 => t.warning,
        _ => t.accent,
    };
    div()
        .w_full()
        .h(px(6.0))
        .rounded(px(999.0))
        .bg(t.active)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui::relative(f))
                .rounded(px(999.0))
                .bg(fill_col),
        )
}

pub fn generation_label(link: &str) -> &str {
    link.strip_prefix("system-")
        .and_then(|name| name.strip_suffix("-link"))
        .unwrap_or(link)
}

/// Miniature neutral Adwaita preview with the palette's accent.
pub fn theme_preview(theme: &ThemeMeta) -> Div {
    let light = theme.mode == "light";
    let side = if light { 0xe9e9e7u32 } else { 0x2b2b30u32 };
    let main = if light { 0xf6f6f5u32 } else { 0x222226u32 };
    let fg = if light { 0x242426u32 } else { 0xffffffffu32 };
    let muted = if light { 0x8a8a90u32 } else { 0x77777fu32 };
    let accent = crate::theme::hex_color(theme.primary);
    div()
        .w_full()
        .h(px(82.0))
        .flex_shrink_0()
        .rounded(px(8.0))
        .overflow_hidden()
        .border_1()
        .border_color(if light {
            gpui::hsla(0.0, 0.0, 0.0, 0.14)
        } else {
            gpui::hsla(0.0, 0.0, 1.0, 0.08)
        })
        .bg(gpui::rgb(main))
        .flex()
        .child(
            div()
                .w(px(24.0))
                .h_full()
                .bg(gpui::rgb(side))
                .p(px(7.0))
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(div().w(px(9.0)).h(px(3.0)).rounded(px(2.0)).bg(accent))
                .child(div().w(px(12.0)).h(px(3.0)).rounded(px(2.0)).bg(gpui::rgb(muted)))
                .child(div().w(px(9.0)).h(px(3.0)).rounded(px(2.0)).bg(gpui::rgb(muted)))
                .child(div().w(px(11.0)).h(px(3.0)).rounded(px(2.0)).bg(gpui::rgb(muted))),
        )
        .child(
            div()
                .flex_1()
                .p(px(10.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .w(px(64.0))
                        .h(px(7.0))
                        .rounded(px(4.0))
                        .bg(gpui::rgb(fg)),
                )
                .child(
                    div()
                        .w(px(104.0))
                        .h(px(4.0))
                        .rounded(px(3.0))
                        .bg(gpui::rgb(muted)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .mt(px(2.0))
                        .child(
                            div()
                                .flex_1()
                                .h(px(15.0))
                                .rounded(px(5.0))
                                .bg(accent),
                        )
                        .child(
                            div()
                                .size(px(13.0))
                                .rounded(px(999.0))
                                .bg(gpui::rgb(muted)),
                        ),
                ),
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
        .gap(px(14.0))
        .p(px(22.0))
        .rounded(px(RADIUS_DIALOG))
        .bg(t.dialog_bg)
        .border_1()
        .border_color(t.border_strong)
        .shadow_lg()
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(3.0))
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
                        .text_size(px(12.5))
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
                .pt(px(4.0))
                .flex()
                .flex_row()
                .flex_wrap()
                .justify_end()
                .gap(px(8.0))
                .child(footer),
        )
}
