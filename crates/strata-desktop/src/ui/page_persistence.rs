//! Workspace 6: Selective Persistence (`persistence`).

use super::design_system::{
    badge, btn, code_pill, empty_state, inset_box, list_row, page_header, panel, section_header,
    separator, split_two_col, BadgeTone, BtnVariant,
};
use super::StrataApp;
use crate::contract::persistence_presets;
use crate::json::JsonValue;
use crate::state::{
    add_persist_path, get_persistence_status, remove_persist_path, set_persistence_preset,
    PersistKind, PersistScope,
};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

fn unescape_proc_mount_path(raw: &str) -> String {
    let unescaped = raw
        .replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\");
    if unescaped.len() > 1 {
        unescaped.trim_end_matches('/').to_string()
    } else {
        unescaped
    }
}

fn read_mounted_paths() -> HashSet<String> {
    fs::read_to_string("/proc/mounts")
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1).map(unescape_proc_mount_path))
        .collect()
}

fn read_builtin_ledger() -> Option<JsonValue> {
    let ledger_path = std::env::var("STRATA_PERSISTENCE_JSON")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/etc/strata/persistence.json"));
    let raw = fs::read_to_string(&ledger_path).ok()?;
    JsonValue::parse(&raw).ok()
}

impl StrataApp {
    pub(super) fn refresh_persistence_state(&mut self, cx: &mut Context<Self>) {
        let doc = self.cached_doc();
        let ps = get_persistence_status(&self.cfg, &doc);
        self.persist.preset = ps.preset;
        self.persist.mounted_paths = read_mounted_paths();
        self.persist.builtin_ledger = read_builtin_ledger();
        cx.notify();
    }

    pub(super) fn render_page_persistence(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let doc = self.cached_doc();
        let ps = get_persistence_status(&self.cfg, &doc);
        let primary_user = doc
            .get("username")
            .and_then(|v| v.as_str())
            .unwrap_or("user")
            .to_string();
        let mounted = &self.persist.mounted_paths;
        let q = self
            .persist
            .search_input
            .read(cx)
            .text()
            .trim()
            .to_ascii_lowercase();

        let zones = split_two_col(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(14.0))
                .rounded(px(8.0))
                .bg(t.ok_bg)
                .border_1()
                .border_color(t.ok_border)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(badge("SURVIVES REBOOT", BadgeTone::Ok, &t))
                        .child(code_pill("/persist (Btrfs)", &t)),
                )
                .child(div().text_size(px(12.0)).text_color(t.fg).child(
                    "Declaratively bind-mounted directories & files plus Btrfs CoW snapshots. Protected across every reboot.",
                ))
                .into_any_element(),
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(14.0))
                .rounded(px(8.0))
                .bg(t.warn_bg)
                .border_1()
                .border_color(t.warn_border)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(badge("WIPED ON REBOOT", BadgeTone::Warn, &t))
                        .child(code_pill("/ (tmpfs)", &t)),
                )
                .child(div().text_size(px(12.0)).text_color(t.fg).child(
                    "Stateless root filesystem & untracked home files. Resets cleanly on reboot to eliminate configuration drift.",
                ))
                .into_any_element(),
        );

        let preset_controls = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .children(persistence_presets().iter().map(|&p| {
                let active = self.persist.preset == p;
                let pv = p.to_string();
                btn(
                    format!("per-pre-{}", p),
                    p,
                    if active {
                        BtnVariant::ChipActive
                    } else {
                        BtnVariant::ChipIdle
                    },
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.persist.preset = pv.clone();
                    cx.notify();
                }))
            }))
            .child(
                btn(
                    "per-apply-pre",
                    "Apply Preset",
                    BtnVariant::Primary,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    let cfg = this.cfg.clone();
                    let preset = this.persist.preset.clone();
                    this.run_save(None, move || set_persistence_preset(&cfg, &preset), cx);
                })),
            )
            .into_any_element();

        let ctrl_panel = panel(&t)
            .child(section_header(
                "Base Persistence Tier",
                Some("Controls the built-in bind-mount set before custom rules below"),
                Some(preset_controls),
                &t,
            ))
            .child(div().text_size(px(12.0)).text_color(t.fg_muted).child(
                "minimal: core identity & user folders  |  workstation: + Flatpak & fwupd  |  developer: + Podman, Docker & libvirt",
            ))
            .child(separator(&t))
            .child(section_header(
                "Add Custom Persistent Path",
                Some("Bind-mount an additional directory or file from /persist"),
                Some(div().w(px(230.0)).child(self.persist.search_input.clone()).into_any_element()),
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
                        btn(
                            "per-scope-u",
                            "User (~/)",
                            if !self.persist.scope_system {
                                BtnVariant::ChipActive
                            } else {
                                BtnVariant::ChipIdle
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.persist.scope_system = false;
                            cx.notify();
                        })),
                    )
                    .child(
                        btn(
                            "per-scope-s",
                            "System (/)",
                            if self.persist.scope_system {
                                BtnVariant::ChipActive
                            } else {
                                BtnVariant::ChipIdle
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.persist.scope_system = true;
                            cx.notify();
                        })),
                    )
                    .child(
                        btn(
                            "per-kind-d",
                            "Directory",
                            if !self.persist.kind_file {
                                BtnVariant::ChipActive
                            } else {
                                BtnVariant::ChipIdle
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.persist.kind_file = false;
                            cx.notify();
                        })),
                    )
                    .child(
                        btn(
                            "per-kind-f",
                            "File",
                            if self.persist.kind_file {
                                BtnVariant::ChipActive
                            } else {
                                BtnVariant::ChipIdle
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.persist.kind_file = true;
                            cx.notify();
                        })),
                    )
                    .child(div().flex_1().min_w(px(220.0)).child(self.persist.path_input.clone()))
                    .child(
                        btn("per-add-btn", "Add Rule", BtnVariant::Primary, false, &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                let cfg = this.cfg.clone();
                                let scope = if this.persist.scope_system {
                                    PersistScope::System
                                } else {
                                    PersistScope::User
                                };
                                let kind = if this.persist.kind_file {
                                    PersistKind::File
                                } else {
                                    PersistKind::Directory
                                };
                                let path = this.persist.path_input.read(cx).text().to_string();
                                let clr = Some(this.persist.path_input.clone());
                                this.run_save(
                                    clr,
                                    move || add_persist_path(&cfg, scope, kind, &path),
                                    cx,
                                );
                            }),
                        ),
                    ),
            );

        let mk_group_card = |id_tag: &str,
                             title: &str,
                             scope: PersistScope,
                             kind: PersistKind,
                             items: Vec<String>,
                             prefix: &str| {
            let filtered: Vec<String> = items
                .into_iter()
                .filter(|it| q.is_empty() || it.to_ascii_lowercase().contains(&q))
                .collect();
            let count = filtered.len();
            let body: AnyElement = if filtered.is_empty() {
                empty_state(
                    if q.is_empty() {
                        "No Custom Rules"
                    } else {
                        "No Matching Rules"
                    },
                    if q.is_empty() {
                        "Only base tier paths are active for this category."
                    } else {
                        "Clear the filter box above to view all rules."
                    },
                    &t,
                )
                .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .children(filtered.into_iter().enumerate().map(|(ix, item)| {
                        let target_mp = match scope {
                            PersistScope::System => item.clone(),
                            PersistScope::User => format!("/home/{}/{}", primary_user, item),
                        };
                        let is_mounted = mounted.contains(&target_mp);
                        let item_rm = item.clone();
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
                                    .child(code_pill(format!("{}{}", prefix, item), &t))
                                    .child(badge(
                                        if is_mounted {
                                            "MOUNTED"
                                        } else {
                                            "PENDING REBOOT"
                                        },
                                        if is_mounted {
                                            BadgeTone::Ok
                                        } else {
                                            BadgeTone::Warn
                                        },
                                        &t,
                                    )),
                            )
                            .child(
                                btn(
                                    format!("per-rm-{}-{}", id_tag, ix),
                                    "Remove",
                                    BtnVariant::Danger,
                                    false,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        let cfg = this.cfg.clone();
                                        let it = item_rm.clone();
                                        this.run_save(
                                            None,
                                            move || remove_persist_path(&cfg, scope, kind, &it),
                                            cx,
                                        );
                                    },
                                )),
                            )
                    }))
                    .into_any_element()
            };

            panel(&t)
                .child(section_header(
                    title.to_string(),
                    None,
                    Some(code_pill(format!("{} rule(s)", count), &t).into_any_element()),
                    &t,
                ))
                .child(body)
        };

        let user_col = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(mk_group_card(
                "ud",
                "User Directories (~/ → /persist)",
                PersistScope::User,
                PersistKind::Directory,
                ps.user_directories,
                "~/",
            ))
            .child(mk_group_card(
                "uf",
                "User Files (~/ → /persist)",
                PersistScope::User,
                PersistKind::File,
                ps.user_files,
                "~/",
            ));

        let sys_col = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(mk_group_card(
                "sd",
                "System Directories (/ → /persist)",
                PersistScope::System,
                PersistKind::Directory,
                ps.system_directories,
                "",
            ))
            .child(mk_group_card(
                "sf",
                "System Files (/ → /persist)",
                PersistScope::System,
                PersistKind::File,
                ps.system_files,
                "",
            ));

        let ledger_path = std::env::var("STRATA_PERSISTENCE_JSON")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/etc/strata/persistence.json"));

        let mut ledger_panel = panel(&t).child(section_header(
            "Built-In StrataOS Persistence Ledger (/etc/strata/persistence.json)",
            Some("Declarative OS baseline paths persisted automatically by stateless.nix"),
            Some(
                btn(
                    "per-toggle-builtins",
                    if self.persist.show_builtins {
                        "Hide Ledger"
                    } else {
                        "Inspect Ledger"
                    },
                    BtnVariant::Tonal,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.persist.show_builtins = !this.persist.show_builtins;
                    cx.notify();
                }))
                .into_any_element(),
            ),
            &t,
        ));

        if self.persist.show_builtins {
            if let Some(ledger) = self.persist.builtin_ledger.as_ref() {
                for (title, key, prefix) in [
                    ("Built-In System Directories", "systemDirectories", ""),
                    ("Built-In System Files", "systemFiles", ""),
                    ("Built-In User Directories", "userDirectories", "~/"),
                    ("Built-In User Files", "userFiles", "~/"),
                ] {
                    let items: Vec<String> = ledger
                        .get_string_list(&[key])
                        .into_iter()
                        .filter(|it| q.is_empty() || it.to_ascii_lowercase().contains(&q))
                        .collect();
                    if !items.is_empty() {
                        ledger_panel = ledger_panel.child(
                            inset_box(&t)
                                .child(section_header(
                                    title,
                                    Some(&format!("{} path(s)", items.len())),
                                    None,
                                    &t,
                                ))
                                .child(
                                    div().flex().flex_row().flex_wrap().gap(px(6.0)).children(
                                        items
                                            .into_iter()
                                            .map(|it| code_pill(format!("{}{}", prefix, it), &t)),
                                    ),
                                ),
                        );
                    }
                }
            } else {
                ledger_panel = ledger_panel.child(div().text_size(px(12.0)).text_color(t.fg_muted).child(
                    format!(
                        "Ledger {} not present on this host (available on booted StrataOS systems).",
                        ledger_path.display()
                    ),
                ));
            }
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "Selective Persistence",
                "StrataOS boots with a clean ephemeral tmpfs root (/). Only paths backed by /persist survive reboots.",
                None,
                &t,
            ))
            .child(zones)
            .child(ctrl_panel)
            .child(split_two_col(user_col.into_any_element(), sys_col.into_any_element()))
            .child(ledger_panel)
            .into_any_element()
    }
}
