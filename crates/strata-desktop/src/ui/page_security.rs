//! Workspace 10: Security, OpenSSH, Extra Users & Persistent Passwords (`security`).

use super::design_system::{
    badge, btn, btn_click, callout, checkbox, code_pill, empty_state, inset_box, kv_row, list_row,
    number_stepper, page_header, panel, section_header, split_two_col, toggle_switch, BadgeTone,
    BtnVariant,
};
use super::state::ConfirmAction;
use super::StrataApp;
use crate::contract::hardening_levels;
use crate::json::JsonValue;
use crate::lifecycle::update_user_password;
use crate::state::{
    add_ssh_key, get_security_status, list_extra_users, load_or_default_manifest, remove_ssh_key,
    upsert_extra_user, SecurityPolicySpec,
};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};

fn has_extra_user_ssh_keys(doc: &JsonValue) -> bool {
    doc.get("extraUsers")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter().any(|u| {
                u.get("authorizedKeys")
                    .and_then(|k| k.as_array())
                    .map(|keys| {
                        keys.iter()
                            .any(|k| !k.as_str().unwrap_or("").trim().is_empty())
                    })
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

fn parse_port_csv(raw: &str) -> Vec<String> {
    raw.split(|c: char| c == ',' || c.is_whitespace())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

impl StrataApp {
    pub(super) fn refresh_security_state(&mut self, cx: &mut Context<Self>) {
        let doc = load_or_default_manifest(&self.cfg);
        let ss = get_security_status(&doc);
        self.security.hardening = ss.hardening;
        self.security.firewall = ss.firewall;
        let tcp_str = ss.allowed_tcp_ports.join(", ");
        let udp_str = ss.allowed_udp_ports.join(", ");
        self.security
            .tcp_ports
            .update(cx, |i, cx| i.set_text(tcp_str, cx));
        self.security
            .udp_ports
            .update(cx, |i, cx| i.set_text(udp_str, cx));
        self.security.apparmor = ss.apparmor;
        self.security.usbguard = ss.usb_guard;
        self.security.fido2 = ss.fido2;
        self.security.auditd = ss.auditd;
        self.security.ssh_enable = ss.ssh_enable;
        self.security.ssh_port = ss.ssh_port;
        self.security.pw_auth = ss.password_authentication;

        if self.security.pw_user.read(cx).text().trim().is_empty() {
            let def_u = doc
                .get("username")
                .and_then(|v| v.as_str())
                .unwrap_or("user")
                .to_string();
            self.security
                .pw_user
                .update(cx, |i, cx| i.set_text(def_u, cx));
        }
        cx.notify();
    }

    pub(super) fn render_page_security(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let doc = self.cached_doc();
        let ss = get_security_status(&doc);
        let extra = list_extra_users(&doc);
        let lockout_warn = self.security.ssh_enable
            && !self.security.pw_auth
            && ss.authorized_keys.is_empty()
            && !has_extra_user_ssh_keys(&doc);

        let hard_sel = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(5.0))
            .children(hardening_levels().iter().map(|&h| {
                let active = self.security.hardening == h;
                let hv = h.to_string();
                btn(
                    format!("sec-hard-{}", h),
                    h,
                    if active {
                        BtnVariant::ChipActive
                    } else {
                        BtnVariant::ChipIdle
                    },
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.security.hardening = hv.clone();
                    cx.notify();
                }))
            }))
            .into_any_element();

        let pol_panel = panel(&t)
            .child(section_header(
                "Host Hardening & OpenSSH",
                Some("Declarative security posture in manifest.json"),
                Some(
                    btn_click(
                        "sec-save-pol",
                        "Save Policy",
                        BtnVariant::Primary,
                        lockout_warn,
                        &t,
                        cx.listener(|this, _, _, cx| {
                            let spec = SecurityPolicySpec {
                                hardening: this.security.hardening.clone(),
                                firewall: this.security.firewall,
                                allowed_tcp_ports: parse_port_csv(
                                    this.security.tcp_ports.read(cx).text(),
                                ),
                                allowed_udp_ports: parse_port_csv(
                                    this.security.udp_ports.read(cx).text(),
                                ),
                                apparmor: this.security.apparmor,
                                usb_guard: this.security.usbguard,
                                fido2: this.security.fido2,
                                auditd: this.security.auditd,
                                ssh_enable: this.security.ssh_enable,
                                ssh_port: this.security.ssh_port,
                                password_authentication: this.security.pw_auth,
                            };
                            let tcp_s = if spec.allowed_tcp_ports.is_empty() {
                                "none".into()
                            } else {
                                spec.allowed_tcp_ports.join(", ")
                            };
                            let udp_s = if spec.allowed_udp_ports.is_empty() {
                                "none".into()
                            } else {
                                spec.allowed_udp_ports.join(", ")
                            };
                            let summary = format!(
                                "Hardening: {}\nFirewall (nftables): {}\nAllowed TCP Ports: {}\nAllowed UDP Ports: {}\nAppArmor: {}\nUSBGuard: {}\nFIDO2 Keys: {}\nLinux Audit (auditd): {}\nOpenSSH + Fail2ban: {} (port {})\nSSH Password Auth: {}",
                                spec.hardening,
                                if spec.firewall { "Enabled" } else { "Disabled" },
                                tcp_s,
                                udp_s,
                                if spec.apparmor { "Enabled" } else { "Disabled" },
                                if spec.usb_guard { "Enabled" } else { "Disabled" },
                                if spec.fido2 { "Enabled" } else { "Disabled" },
                                if spec.auditd { "Enabled" } else { "Disabled" },
                                if spec.ssh_enable { "Enabled" } else { "Disabled" },
                                spec.ssh_port,
                                if spec.password_authentication { "Enabled" } else { "Key-only" },
                            );
                            let danger = !spec.firewall;
                            this.open_confirm(
                                "Confirm Security Policy Update",
                                "Write updated host security & OpenSSH policy to manifest.json?",
                                Some(summary),
                                "Save Security Policy",
                                danger,
                                ConfirmAction::SaveSecurityPolicy { spec },
                                cx,
                            );
                        }),
                    )
                    .into_any_element(),
                ),
                &t,
            ))
            .child(kv_row("Kernel Hardening Tier", hard_sel, &t))
            .child(kv_row(
                "Firewall (nftables)",
                toggle_switch(
                    "sec-fw",
                    self.security.firewall,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.firewall = !this.security.firewall;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row("Allowed TCP Ports", self.security.tcp_ports.clone().into_any_element(), &t))
            .child(kv_row("Allowed UDP Ports", self.security.udp_ports.clone().into_any_element(), &t))
            .child(kv_row(
                "AppArmor MAC LSM",
                toggle_switch(
                    "sec-aa",
                    self.security.apparmor,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.apparmor = !this.security.apparmor;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "USBGuard Device Policy",
                toggle_switch(
                    "sec-usb",
                    self.security.usbguard,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.usbguard = !this.security.usbguard;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "FIDO2 / Security Keys",
                toggle_switch(
                    "sec-fido",
                    self.security.fido2,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.fido2 = !this.security.fido2;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Linux Audit (auditd)",
                toggle_switch(
                    "sec-auditd",
                    self.security.auditd,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.auditd = !this.security.auditd;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "OpenSSH + Fail2ban",
                toggle_switch(
                    "sec-ssh",
                    self.security.ssh_enable,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.ssh_enable = !this.security.ssh_enable;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "OpenSSH TCP Port",
                number_stepper(
                    "sec-sshp",
                    self.security.ssh_port,
                    "",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.ssh_port = (this.security.ssh_port - 1).max(1);
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.security.ssh_port = (this.security.ssh_port + 1).min(65535);
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "SSH Password Auth",
                toggle_switch(
                    "sec-pwauth",
                    self.security.pw_auth,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.pw_auth = !this.security.pw_auth;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .when(lockout_warn, |d| {
                d.child(callout(
                    BadgeTone::Err,
                    "LOCKOUT GUARD",
                    "OpenSSH is enabled with password auth disabled and zero authorized keys. Add a public key below before saving.",
                    None,
                    &t,
                ))
            });

        let keys_body: AnyElement = if ss.authorized_keys.is_empty() {
            empty_state(
                "No Authorized SSH Keys",
                "Add an ssh-ed25519 or RSA public key above before disabling password auth.",
                &t,
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(ss.authorized_keys.into_iter().enumerate().map(|(ix, key)| {
                    let k_rm = key.clone();
                    let display_key = if key.chars().count() > 64 {
                        let parts: Vec<&str> = key.split_whitespace().collect();
                        if parts.len() >= 3 {
                            let body_prefix: String = parts[1].chars().take(20).collect();
                            format!("{} {}… {}", parts[0], body_prefix, parts[2])
                        } else {
                            let head: String = key.chars().take(36).collect();
                            let tail_chars: Vec<char> = key.chars().collect();
                            let tail_start = tail_chars.len().saturating_sub(16);
                            let tail: String = tail_chars[tail_start..].iter().collect();
                            format!("{}…{}", head, tail)
                        }
                    } else {
                        key.clone()
                    };
                    list_row(&t)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(180.0))
                                .font_family("JetBrains Mono")
                                .text_size(px(11.5))
                                .text_color(t.fg)
                                .child(display_key),
                        )
                        .child(
                            btn(
                                format!("sec-rmk-{}", ix),
                                "Remove",
                                BtnVariant::Danger,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let cfg = this.cfg.clone();
                                    let k = k_rm.clone();
                                    this.run_save(None, move || remove_ssh_key(&cfg, &k), cx);
                                },
                            )),
                        )
                }))
                .into_any_element()
        };

        let keys_panel = panel(&t)
            .child(section_header(
                "Authorized SSH Public Keys",
                Some("Ed25519 / RSA keys authorized for primary user"),
                None,
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(200.0))
                            .child(self.security.new_key.clone()),
                    )
                    .child(
                        btn("sec-add-key", "Add Key", BtnVariant::Primary, false, &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                let cfg = this.cfg.clone();
                                let key = this.security.new_key.read(cx).text().to_string();
                                let clr = Some(this.security.new_key.clone());
                                this.run_save(clr, move || add_ssh_key(&cfg, &key), cx);
                            }),
                        ),
                    ),
            )
            .child(keys_body);

        let left_col = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(pol_panel)
            .child(keys_panel);

        let sec_p1 = self.security.pw1.read(cx).text();
        let sec_p2 = self.security.pw2.read(cx).text();
        let (pw_match_txt, pw_match_tone, pw_can_submit) = if sec_p1.is_empty() {
            ("Enter a new password", BadgeTone::Muted, false)
        } else if sec_p2.is_empty() {
            ("Confirm new password", BadgeTone::Warn, false)
        } else if sec_p1 == sec_p2 {
            ("Passwords match ✓", BadgeTone::Ok, true)
        } else {
            ("Passwords do not match", BadgeTone::Err, false)
        };

        let pw_panel = panel(&t)
            .child(section_header(
                "Persistent User Password",
                Some("Hashed with yescrypt and stored isolated at /persist/secrets/<user>.passwd (mode 0600)"),
                None,
                &t,
            ))
            .child(inset_box(&t).child(div().text_size(px(11.5)).text_color(t.fg_muted).child(
                "Plaintext passwords are never written to manifest.json or the Nix store. Hashing and privileged writes run off the UI thread.",
            )))
            .child(kv_row("Target Username", self.security.pw_user.clone().into_any_element(), &t))
            .child(kv_row("New Password", self.security.pw1.clone().into_any_element(), &t))
            .child(kv_row("Confirm Password", self.security.pw2.clone().into_any_element(), &t))
            .child(kv_row("Status", badge(pw_match_txt, pw_match_tone, &t).into_any_element(), &t))
            .child(btn_click(
                "sec-upd-pw",
                "Update Persistent Password",
                BtnVariant::Primary,
                !pw_can_submit,
                &t,
                cx.listener(|this, _, _, cx| {
                    let cfg = this.cfg.clone();
                    let u = this.security.pw_user.read(cx).text().to_string();
                    let p1 = this.security.pw1.read(cx).text().to_string();
                    let p2 = this.security.pw2.read(cx).text().to_string();
                    if p1.is_empty() || p1 != p2 {
                        this.set_status(false, "Passwords must be non-empty and match.", cx);
                        return;
                    }
                    let e1 = this.security.pw1.clone();
                    let e2 = this.security.pw2.clone();
                    this.run_action(
                        "Hashing and writing persistent password (0600)...",
                        None,
                        true,
                        move || update_user_password(&cfg, &u, &p1, &p2),
                        cx,
                    );
                    e1.update(cx, |i, cx| i.clear(cx));
                    e2.update(cx, |i, cx| i.clear(cx));
                }),
            ));

        let extra_body: AnyElement = if extra.is_empty() {
            empty_state(
                "No Additional Local Users",
                "Only the primary manifest user is declared. Add another account above if needed.",
                &t,
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(extra.into_iter().enumerate().map(|(ix, u)| {
                    let uname_rm = u.username.clone();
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
                                .child(code_pill(u.username, &t))
                                .child(badge(
                                    if u.wheel { "WHEEL" } else { "STANDARD" },
                                    if u.wheel { BadgeTone::Warn } else { BadgeTone::Ok },
                                    &t,
                                ))
                                .child(div().text_size(px(11.5)).text_color(t.fg_muted).child(
                                    format!("{} SSH key(s)", u.authorized_keys.len()),
                                )),
                        )
                        .child(
                            btn(format!("sec-rmu-{}", ix), "Remove", BtnVariant::Danger, false, &t)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_confirm(
                                        "Remove Declarative User",
                                        format!("Remove '{}' from manifest.json extraUsers?", uname_rm),
                                        Some("The user's persistent password file in /persist/secrets is not deleted automatically.".into()),
                                        "Remove User",
                                        true,
                                        ConfirmAction::RemoveExtraUser {
                                            username: uname_rm.clone(),
                                        },
                                        cx,
                                    );
                                })),
                        )
                }))
                .into_any_element()
        };

        let users_panel = panel(&t)
            .child(section_header(
                "Additional Local Users (extraUsers)",
                Some("Declarative non-primary accounts persisted in manifest.json"),
                None,
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(180.0))
                            .child(self.security.extra_user.clone()),
                    )
                    .child(checkbox(
                        "sec-eu-wheel",
                        self.security.extra_wheel,
                        "wheel (sudo)",
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.security.extra_wheel = !this.security.extra_wheel;
                            cx.notify();
                        }),
                    ))
                    .child(
                        btn("sec-eu-add", "Add / Update", BtnVariant::Primary, false, &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                let uname =
                                    this.security.extra_user.read(cx).text().trim().to_string();
                                if uname.is_empty() {
                                    this.set_status(
                                        false,
                                        "Enter a username for extraUsers first.",
                                        cx,
                                    );
                                    return;
                                }
                                let cfg = this.cfg.clone();
                                let wheel = this.security.extra_wheel;
                                let clr = Some(this.security.extra_user.clone());
                                this.run_save(
                                    clr,
                                    move || upsert_extra_user(&cfg, &uname, wheel),
                                    cx,
                                );
                            }),
                        ),
                    ),
            )
            .child(extra_body);

        let right_col = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(pw_panel)
            .child(users_panel);

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "Security, OpenSSH & Passwords",
                "Manage kernel hardening tiers, nftables firewall ports, AppArmor, USBGuard, FIDO2, OpenSSH, and 0600 yescrypt passwords.",
                None,
                &t,
            ))
            .child(split_two_col(left_col.into_any_element(), right_col.into_any_element()))
            .into_any_element()
    }
}
