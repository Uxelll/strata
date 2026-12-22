//! Security, access, and accounts (`security`).

use super::design_system::{
    btn, btn_click, checkbox_row, notice, row, row_icon, row_text, rows_card,
    section_title, segment, segmented_bar, status_text, stepper, switch, BadgeTone, BtnVariant,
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
use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, Window};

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

fn field_row(
    label: &'static str,
    control: AnyElement,
    t: &crate::theme::DesignTokens,
) -> Div {
    div()
        .w_full()
        .min_w(px(0.0))
        .px(px(14.0))
        .py(px(10.0))
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.fg_secondary)
                .child(label),
        )
        .child(div().w_full().min_w(px(0.0)).flex().flex_col().child(control))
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

        let save_btn = btn_click(
            "sec-save-pol",
            "Save security policy",
            BtnVariant::Suggested,
            lockout_warn,
            &t,
            cx.listener(|this, _, _, cx| {
                let spec = SecurityPolicySpec {
                    hardening: this.security.hardening.clone(),
                    firewall: this.security.firewall,
                    allowed_tcp_ports: parse_port_csv(this.security.tcp_ports.read(cx).text()),
                    allowed_udp_ports: parse_port_csv(this.security.udp_ports.read(cx).text()),
                    apparmor: this.security.apparmor,
                    usb_guard: this.security.usbguard,
                    fido2: this.security.fido2,
                    auditd: this.security.auditd,
                    ssh_enable: self_ssh_enabled(this),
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
                    "Confirm security policy update",
                    "Write the updated host security and OpenSSH policy to manifest.json?",
                    Some(summary),
                    "Save security policy",
                    danger,
                    ConfirmAction::SaveSecurityPolicy { spec },
                    cx,
                );
            }),
        )
        .into_any_element();

        let hardening_bar = {
            let mut bar = segmented_bar(&t);
            for &h in hardening_levels() {
                let active = self.security.hardening == h;
                let hv = h.to_string();
                bar = bar.child(
                    segment(format!("sec-hard-{}", h), h, active, &t).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.security.hardening = hv.clone();
                            cx.notify();
                        },
                    )),
                );
            }
            bar
        };

        let mut device_rows: Vec<Div> = vec![
            row(&t)
                .child(row_icon("shield", BadgeTone::Muted, &t))
                .child(row_text(
                    "Kernel hardening tier",
                    "Baseline kernel and userspace protection profile",
                    &t,
                ))
                .child(hardening_bar),
            row(&t)
                .child(row_icon("shield", BadgeTone::Muted, &t))
                .child(row_text(
                    "Firewall (nftables)",
                    "Block unsolicited incoming connections",
                    &t,
                ))
                .child(switch(
                    "sec-fw",
                    self.security.firewall,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.firewall = !this.security.firewall;
                        cx.notify();
                    }),
                )),
            div()
                .w_full()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .flex_wrap()
                .items_start()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(260.0))
                        .flex()
                        .flex_col()
                        .child(field_row(
                            "Allowed TCP ports",
                            self.security.tcp_ports.clone().into_any_element(),
                            &t,
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(260.0))
                        .flex()
                        .flex_col()
                        .child(field_row(
                            "Allowed UDP ports",
                            self.security.udp_ports.clone().into_any_element(),
                            &t,
                        )),
                )
                .border_t_1()
                .border_color(t.border),
            row(&t)
                .child(row_icon("lock", BadgeTone::Muted, &t))
                .child(row_text(
                    "AppArmor",
                    "Confine applications to the resources they need",
                    &t,
                ))
                .child(switch(
                    "sec-aa",
                    self.security.apparmor,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.apparmor = !this.security.apparmor;
                        cx.notify();
                    }),
                )),
            row(&t)
                .child(row_icon("key", BadgeTone::Muted, &t))
                .child(row_text(
                    "USBGuard device policy",
                    "Allow only approved USB devices",
                    &t,
                ))
                .child(switch(
                    "sec-usb",
                    self.security.usbguard,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.usbguard = !this.security.usbguard;
                        cx.notify();
                    }),
                )),
            row(&t)
                .child(row_icon("key", BadgeTone::Muted, &t))
                .child(row_text(
                    "FIDO2 security keys",
                    "Allow hardware security keys for authentication",
                    &t,
                ))
                .child(switch(
                    "sec-fido",
                    self.security.fido2,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.fido2 = !this.security.fido2;
                        cx.notify();
                    }),
                )),
            row(&t)
                .child(row_icon("activity", BadgeTone::Muted, &t))
                .child(row_text(
                    "Linux audit (auditd)",
                    "Record security-relevant system events",
                    &t,
                ))
                .child(switch(
                    "sec-auditd",
                    self.security.auditd,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.auditd = !this.security.auditd;
                        cx.notify();
                    }),
                )),
        ];
        if lockout_warn {
            device_rows.push(
                row(&t).child(notice(
                    BadgeTone::Err,
                    "Lockout guard",
                    "OpenSSH is enabled with password login disabled and no authorized keys. Add a public key before saving.",
                    None,
                    &t,
                )),
            );
        }
        let protection_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "Device protection",
                Some("Review firewall and hardening settings before saving"),
                Some(save_btn),
                &t,
            ))
            .child(rows_card(&t, device_rows));

        // Remote access and keys.
        let mut key_rows: Vec<Div> = Vec::new();
        key_rows.push(
            row(&t)
                .child(row_icon("terminal", BadgeTone::Muted, &t))
                .child(row_text(
                    "SSH server",
                    "Allow other computers to connect to this device",
                    &t,
                ))
                .child(switch(
                    "sec-ssh",
                    self.security.ssh_enable,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.ssh_enable = !this.security.ssh_enable;
                        cx.notify();
                    }),
                )),
        );
        key_rows.push(
            row(&t)
                .child(row_icon("globe", BadgeTone::Muted, &t))
                .child(row_text("SSH port", "TCP port used by OpenSSH", &t))
                .child(stepper(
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
                )),
        );
        key_rows.push(
            row(&t)
                .child(row_icon("key", BadgeTone::Muted, &t))
                .child(row_text(
                    "SSH password authentication",
                    "When disabled, only authorized keys can sign in",
                    &t,
                ))
                .child(switch(
                    "sec-pwauth",
                    self.security.pw_auth,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.security.pw_auth = !this.security.pw_auth;
                        cx.notify();
                    }),
                )),
        );
        if ss.authorized_keys.is_empty() {
            key_rows.push(
                row(&t)
                    .child(row_icon("key", BadgeTone::Muted, &t))
                    .child(row_text(
                        "No authorized SSH keys",
                        "Add an ssh-ed25519 or RSA public key below before disabling password login.",
                        &t,
                    )),
            );
        } else {
            for (ix, key) in ss.authorized_keys.iter().enumerate() {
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
                key_rows.push(
                    row(&t)
                        .child(row_icon("key", BadgeTone::Ok, &t))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(180.0))
                                .font_family("JetBrains Mono")
                                .text_size(px(11.0))
                                .text_color(t.fg)
                                .child(display_key),
                        )
                        .child(
                            btn(
                                format!("sec-rmk-{}", ix),
                                "Remove",
                                BtnVariant::Flat,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let cfg = this.cfg.clone();
                                let k = k_rm.clone();
                                this.run_save(None, move || remove_ssh_key(&cfg, &k), cx);
                            })),
                        ),
                );
            }
        }
        key_rows.push(
            row(&t)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(200.0))
                        .flex()
                        .flex_col()
                        .child(self.security.new_key.clone()),
                )
                .child(
                    btn("sec-add-key", "Add key", BtnVariant::Suggested, false, &t).on_click(
                        cx.listener(|this, _, _, cx| {
                            let cfg = this.cfg.clone();
                            let key = this.security.new_key.read(cx).text().to_string();
                            let clr = Some(this.security.new_key.clone());
                            this.run_save(clr, move || add_ssh_key(&cfg, &key), cx);
                        }),
                    ),
                ),
        );
        let remote_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "Remote access",
                Some("OpenSSH and trusted public keys for the primary user"),
                None,
                &t,
            ))
            .child(rows_card(&t, key_rows));

        // Password group.
        let sec_p1 = self.security.pw1.read(cx).text();
        let sec_p2 = self.security.pw2.read(cx).text();
        let (pw_match_txt, pw_match_tone, pw_can_submit) = if sec_p1.is_empty() {
            ("Enter a new password", BadgeTone::Muted, false)
        } else if sec_p2.is_empty() {
            ("Confirm the new password", BadgeTone::Warn, false)
        } else if sec_p1 == sec_p2 {
            ("Passwords match", BadgeTone::Ok, true)
        } else {
            ("Passwords do not match", BadgeTone::Err, false)
        };
        let mut pw_rows: Vec<Div> = vec![
            field_row(
                "Target username",
                self.security.pw_user.clone().into_any_element(),
                &t,
            ),
            field_row(
                "New password",
                self.security.pw1.clone().into_any_element(),
                &t,
            )
            .border_t_1()
            .border_color(t.border),
            field_row(
                "Confirm password",
                self.security.pw2.clone().into_any_element(),
                &t,
            )
            .border_t_1()
            .border_color(t.border),
            row(&t)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(180.0))
                        .text_size(px(11.5))
                        .line_height(px(17.0))
                        .text_color(t.fg_muted)
                        .child("Passwords are hashed with yescrypt and stored isolated at /persist/secrets/<user>.passwd (mode 0600). Plaintext is never written to manifest.json or the Nix store."),
                )
                .child(status_text(
                    if pw_match_tone == BadgeTone::Ok {
                        "check-circle"
                    } else if pw_match_tone == BadgeTone::Err {
                        "alert"
                    } else {
                        "info"
                    },
                    pw_match_txt,
                    pw_match_tone,
                    &t,
                )),
            row(&t).child(
                btn_click(
                    "sec-upd-pw",
                    "Update persistent password",
                    BtnVariant::Suggested,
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
                ),
            ),
        ];
        pw_rows.push(row(&t));
        let password_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "Change your password",
                Some("Hashing and privileged writes run off the UI thread"),
                None,
                &t,
            ))
            .child(rows_card(&t, pw_rows));

        // Additional accounts.
        let mut account_rows: Vec<Div> = Vec::new();
        if extra.is_empty() {
            account_rows.push(
                row(&t)
                    .child(row_icon("user", BadgeTone::Muted, &t))
                    .child(row_text(
                        "No additional local users",
                        "Only the primary manifest user is declared.",
                        &t,
                    )),
            );
        } else {
            for (ix, u) in extra.into_iter().enumerate() {
                let uname_rm = u.username.clone();
                account_rows.push(
                    row(&t)
                        .child(row_icon("user", BadgeTone::Muted, &t))
                        .child(row_text(
                            u.username.clone(),
                            format!(
                                "{} · {} SSH key(s)",
                                if u.wheel { "Administrator (wheel)" } else { "Standard user" },
                                u.authorized_keys.len()
                            ),
                            &t,
                        ))
                        .child(
                            btn(
                                format!("sec-rmu-{}", ix),
                                "Remove",
                                BtnVariant::Flat,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_confirm(
                                    "Remove declarative user?",
                                    format!("Remove '{}' from manifest.json extraUsers?", uname_rm),
                                    Some("The user's persistent password file in /persist/secrets is not deleted automatically.".into()),
                                    "Remove user",
                                    true,
                                    ConfirmAction::RemoveExtraUser {
                                        username: uname_rm.clone(),
                                    },
                                    cx,
                                );
                            })),
                        ),
                );
            }
        }
        account_rows.push(
            row(&t)
                .items_center()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(180.0))
                                .flex()
                                .flex_col()
                                .child(self.security.extra_user.clone()),
                        )
                        .child(checkbox_row(
                            "sec-eu-wheel",
                            self.security.extra_wheel,
                            "Administrator (wheel)",
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.security.extra_wheel = !this.security.extra_wheel;
                                cx.notify();
                            }),
                        ))
                        .child(
                            btn(
                                "sec-eu-add",
                                "Add or update",
                                BtnVariant::Suggested,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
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
                                this.run_save(clr, move || upsert_extra_user(&cfg, &uname, wheel), cx);
                            })),
                        ),
                ),
        );
        let accounts_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "Other accounts",
                Some("Manage additional local users in the system configuration"),
                None,
                &t,
            ))
            .child(rows_card(&t, account_rows));

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .px(px(4.0))
                    .text_size(px(13.0))
                    .line_height(px(19.0))
                    .text_color(t.fg_muted)
                    .child("Manage sign-in, remote access, and protection for this computer."),
            )
            .child(protection_section)
            .child(remote_section)
            .child(password_section)
            .child(accounts_section)
            .into_any_element()
    }
}

fn self_ssh_enabled(this: &StrataApp) -> bool {
    this.security.ssh_enable
}
