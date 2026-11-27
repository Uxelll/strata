//! Workspace 8: Display, Hardware Topology & Wayland Monitors (`display`).

use super::design_system::{
    badge, btn, btn_click, code_pill, empty_state, kv_row, list_row, number_stepper, page_header,
    panel, section_header, split_two_col, toggle_switch, BadgeTone, BtnVariant,
};
use super::state::ConfirmAction;
use super::StrataApp;
use crate::contract::audio_profiles;
use crate::hardware::detect_drm_outputs;
use crate::schema::{DESKTOP_MOTION_PROFILES, ROTATIONS, VRR_MODES};
use crate::state::{
    get_desktop_prefs, list_monitors, remove_monitor, set_monitor, update_desktop_prefs,
    DesktopDisplayPrefs, MonitorConfig,
};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};

impl StrataApp {
    pub(super) fn refresh_display_state(&mut self, cx: &mut Context<Self>) {
        let doc = self.cached_doc();
        let dp = get_desktop_prefs(&doc);
        self.display.motion_profile = dp.motion_profile;
        self.display.audio_profile = dp.audio_profile;
        self.display.kde_connect = dp.kde_connect;
        self.display.night_light_enable = dp.night_light_enable;
        self.display.night_light_temp = dp.night_light_temperature;
        self.display.detected_outputs = detect_drm_outputs();
        cx.notify();
    }

    pub(super) fn render_page_display(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let doc = self.cached_doc();
        let mons = list_monitors(&doc);

        let motion_sel = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(5.0))
            .children(DESKTOP_MOTION_PROFILES.iter().map(|&mp| {
                let active = self.display.motion_profile == mp;
                let mv = mp.to_string();
                btn(
                    format!("dsp-mp-{}", mp),
                    mp,
                    if active {
                        BtnVariant::ChipActive
                    } else {
                        BtnVariant::ChipIdle
                    },
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.display.motion_profile = mv.clone();
                    cx.notify();
                }))
            }))
            .into_any_element();

        let audio_sel = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(5.0))
            .children(audio_profiles().iter().map(|&ap| {
                let active = self.display.audio_profile == ap;
                let av = ap.to_string();
                btn(
                    format!("dsp-ap-{}", ap),
                    ap,
                    if active {
                        BtnVariant::ChipActive
                    } else {
                        BtnVariant::ChipIdle
                    },
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.display.audio_profile = av.clone();
                    cx.notify();
                }))
            }))
            .into_any_element();

        let prefs_panel = panel(&t)
            .child(section_header(
                "Desktop & Audio Experience",
                Some("KWin motion cadence, PipeWire latency, Night Light & KDE Connect"),
                Some(
                    btn("dsp-apply-prefs", "Apply", BtnVariant::Primary, false, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let cfg = this.cfg.clone();
                            let prefs = DesktopDisplayPrefs {
                                motion_profile: this.display.motion_profile.clone(),
                                audio_profile: this.display.audio_profile.clone(),
                                kde_connect: this.display.kde_connect,
                                night_light_enable: this.display.night_light_enable,
                                night_light_temperature: this.display.night_light_temp,
                            };
                            this.run_save(None, move || update_desktop_prefs(&cfg, &prefs), cx);
                        }))
                        .into_any_element(),
                ),
                &t,
            ))
            .child(kv_row("Motion Profile", motion_sel, &t))
            .child(kv_row("PipeWire Audio Latency", audio_sel, &t))
            .child(kv_row(
                "Night Light (KWin)",
                toggle_switch(
                    "dsp-nl-sw",
                    self.display.night_light_enable,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.display.night_light_enable = !this.display.night_light_enable;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Night Light Temp (K)",
                number_stepper(
                    "dsp-nl-temp",
                    self.display.night_light_temp,
                    "K",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.display.night_light_temp =
                            (this.display.night_light_temp - 100).max(1500);
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.display.night_light_temp =
                            (this.display.night_light_temp + 100).min(6500);
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "KDE Connect",
                toggle_switch(
                    "dsp-kdec-sw",
                    self.display.kde_connect,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.display.kde_connect = !this.display.kde_connect;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ));

        let mons_empty = mons.is_empty();
        let mons_body: AnyElement = if mons_empty {
            empty_state(
                "Automatic Wayland Layout",
                "Managed automatically by KWin Wayland with capability-checked VRR. Add an override on the right.",
                &t,
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(mons.into_iter().enumerate().map(|(ix, m)| {
                    let m_edit = m.clone();
                    let out_rm = m.output.clone();
                    list_row(&t)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(180.0))
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(code_pill(m.output.clone(), &t))
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .text_color(t.fg)
                                                .child(m.mode.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .text_size(px(11.5))
                                        .text_color(t.fg_muted)
                                        .child(format!(
                                            "pos={} · scale={} · vrr={} · rot={}",
                                            m.position, m.scale, m.vrr, m.rotation
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(6.0))
                                .child(
                                    btn(
                                        format!("dsp-ed-{}", ix),
                                        "Edit",
                                        BtnVariant::Tonal,
                                        false,
                                        &t,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.display.out_input.update(cx, |i, cx| {
                                                i.set_text(m_edit.output.clone(), cx)
                                            });
                                            this.display.mode_input.update(cx, |i, cx| {
                                                i.set_text(m_edit.mode.clone(), cx)
                                            });
                                            this.display.pos_input.update(cx, |i, cx| {
                                                i.set_text(m_edit.position.clone(), cx)
                                            });
                                            this.display.scale_input.update(cx, |i, cx| {
                                                i.set_text(m_edit.scale.clone(), cx)
                                            });
                                            this.display.vrr = m_edit.vrr.clone();
                                            this.display.rotation = m_edit.rotation.clone();
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    btn(
                                        format!("dsp-rm-{}", ix),
                                        "Remove",
                                        BtnVariant::Danger,
                                        false,
                                        &t,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let cfg = this.cfg.clone();
                                            let o = out_rm.clone();
                                            this.run_save(
                                                None,
                                                move || remove_monitor(&cfg, &o),
                                                cx,
                                            );
                                        },
                                    )),
                                ),
                        )
                }))
                .into_any_element()
        };

        let list_panel = panel(&t)
            .child(section_header(
                "Declared Monitor Outputs",
                Some("Click Edit on an output to load it into the editor"),
                Some(
                    btn_click(
                        "dsp-clr",
                        "Clear Overrides",
                        BtnVariant::Danger,
                        mons_empty,
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.open_confirm(
                                "Clear Monitor Overrides",
                                "Remove all declarative monitor overrides and revert to automatic KWin Wayland layout?",
                                None,
                                "Clear All",
                                true,
                                ConfirmAction::ClearMonitors,
                                cx,
                            );
                        }),
                    )
                    .into_any_element(),
                ),
                &t,
            ))
            .child(mons_body);

        let left_col = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(prefs_panel)
            .child(list_panel);

        // Right Column: Detected Kernel DRM Connectors + Monitor Output Editor
        let det_body: AnyElement = if self.display.detected_outputs.is_empty() {
            div().text_size(px(12.0)).text_color(t.fg_muted).child(
                "No DRM connectors reported in /sys/class/drm (headless/VM or restricted environment).",
            ).into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(
                    self.display
                        .detected_outputs
                        .iter()
                        .enumerate()
                        .map(|(ix, d)| {
                            let conn = d.connector.clone();
                            let mode_str = d
                                .modes
                                .first()
                                .cloned()
                                .unwrap_or_else(|| "preferred".into());
                            let ms_pick = mode_str.clone();
                            list_row(&t)
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(180.0))
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(code_pill(d.connector.clone(), &t))
                                        .child(badge(
                                            if d.connected { "CONNECTED" } else { "OFFLINE" },
                                            if d.connected {
                                                BadgeTone::Ok
                                            } else {
                                                BadgeTone::Muted
                                            },
                                            &t,
                                        ))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(t.fg_muted)
                                                .child(mode_str),
                                        ),
                                )
                                .child(
                                    btn(
                                        format!("dsp-use-{}", ix),
                                        "Use",
                                        BtnVariant::Tonal,
                                        false,
                                        &t,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.display
                                                .out_input
                                                .update(cx, |i, cx| i.set_text(conn.clone(), cx));
                                            if ms_pick != "preferred" {
                                                this.display.mode_input.update(cx, |i, cx| {
                                                    i.set_text(ms_pick.clone(), cx)
                                                });
                                            }
                                            cx.notify();
                                        },
                                    )),
                                )
                        }),
                )
                .into_any_element()
        };

        let det_panel = panel(&t)
            .child(section_header(
                "Detected Kernel Display Outputs",
                Some("Live /sys/class/drm connectors — click one to pre-fill the editor below"),
                Some(
                    btn("dsp-scan", "Scan Connectors", BtnVariant::Tonal, false, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.display.detected_outputs = detect_drm_outputs();
                            this.set_status(
                                true,
                                format!(
                                    "Scanned {} DRM connector(s).",
                                    this.display.detected_outputs.len()
                                ),
                                cx,
                            );
                        }))
                        .into_any_element(),
                ),
                &t,
            ))
            .child(det_body);

        let vrr_sel = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(5.0))
            .children(VRR_MODES.iter().map(|&v| {
                let active = self.display.vrr == v;
                let vv = v.to_string();
                btn(
                    format!("dsp-vrr-{}", v),
                    v,
                    if active {
                        BtnVariant::ChipActive
                    } else {
                        BtnVariant::ChipIdle
                    },
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.display.vrr = vv.clone();
                    cx.notify();
                }))
            }))
            .into_any_element();

        let rot_sel = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(5.0))
            .children(ROTATIONS.iter().map(|&r| {
                let active = self.display.rotation == r;
                let rv = r.to_string();
                btn(
                    format!("dsp-rot-{}", r),
                    r,
                    if active {
                        BtnVariant::ChipActive
                    } else {
                        BtnVariant::ChipIdle
                    },
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.display.rotation = rv.clone();
                    cx.notify();
                }))
            }))
            .into_any_element();

        let edit_panel = panel(&t)
            .child(section_header(
                "Monitor Output Editor",
                Some("Add or update a Wayland connector override"),
                Some(
                    btn(
                        "dsp-save-mon",
                        "Save Output",
                        BtnVariant::Primary,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let cfg = this.cfg.clone();
                        let mon = MonitorConfig {
                            output: this.display.out_input.read(cx).text().to_string(),
                            mode: this.display.mode_input.read(cx).text().to_string(),
                            position: this.display.pos_input.read(cx).text().to_string(),
                            scale: this.display.scale_input.read(cx).text().to_string(),
                            vrr: this.display.vrr.clone(),
                            rotation: this.display.rotation.clone(),
                        };
                        this.run_save(None, move || set_monitor(&cfg, mon), cx);
                    }))
                    .into_any_element(),
                ),
                &t,
            ))
            .child(kv_row(
                "Connector",
                self.display.out_input.clone().into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Mode / Refresh",
                self.display.mode_input.clone().into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Logical Position",
                self.display.pos_input.clone().into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Scale Factor",
                self.display.scale_input.clone().into_any_element(),
                &t,
            ))
            .child(kv_row("VRR Policy", vrr_sel, &t))
            .child(kv_row("Rotation", rot_sel, &t));

        let right_col = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(det_panel)
            .child(edit_panel);

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "Display & Wayland Monitors",
                "Manage KWin Wayland compositor motion profile, detected DRM connectors, and declarative multi-monitor layout overrides.",
                None,
                &t,
            ))
            .child(split_two_col(left_col.into_any_element(), right_col.into_any_element()))
            .into_any_element()
    }
}
