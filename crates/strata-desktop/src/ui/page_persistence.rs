//! Selective persistence (`persistence`).

use super::design_system::{
    btn, card, code_inline, notice, row, row_icon, row_text, rows_card,
    section_title, segment, segmented_bar, status_text, BadgeTone, BtnVariant,
};
use super::StrataApp;
use crate::contract::persistence_presets;
use crate::json::JsonValue;
use crate::state::{
    add_persist_path, get_persistence_status, remove_persist_path, set_persistence_preset,
    PersistKind, PersistScope,
};
use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, Window};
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
        let mounted = self.persist.mounted_paths.clone();
        let q = self
            .persist
            .search_input
            .read(cx)
            .text()
            .trim()
            .to_ascii_lowercase();

        let intro_text = div()
            .w_full()
            .min_w(px(0.0))
            .px(px(4.0))
            .text_size(px(13.0))
            .line_height(px(19.0))
            .text_color(t.fg_muted)
            .child("Persistence keeps files and settings safe across resets and updates. Paths listed here are stored on /persist.");

        let zones = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(12.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(260.0))
                    .child(notice(
                        BadgeTone::Ok,
                        "Survives reboot",
                        "Declarative bind-mounted directories and files, plus Btrfs snapshots, are kept across every restart.",
                        Some(code_inline("/persist (Btrfs)", &t).into_any_element()),
                        &t,
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(260.0))
                    .child(notice(
                        BadgeTone::Warn,
                        "Wiped on reboot",
                        "The stateless root filesystem and untracked home files reset cleanly on every restart.",
                        Some(code_inline("/ (tmpfs)", &t).into_any_element()),
                        &t,
                    )),
            );

        // Presets.
        let preset_bar = {
            let mut bar = segmented_bar(&t);
            for &p in persistence_presets() {
                let active = self.persist.preset == p;
                let pv = p.to_string();
                bar = bar.child(
                    segment(format!("per-pre-{}", p), p, active, &t).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.persist.preset = pv.clone();
                            cx.notify();
                        },
                    )),
                );
            }
            bar
        };
        let apply_preset = btn(
            "per-apply-pre",
            "Apply preset",
            BtnVariant::Suggested,
            false,
            &t,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            let cfg = this.cfg.clone();
            let preset = this.persist.preset.clone();
            this.run_save(None, move || set_persistence_preset(&cfg, &preset), cx);
        }))
        .into_any_element();
        let preset_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "Quick setup",
                Some("Minimal keeps core identity; workstation adds Flatpak and fwupd; developer adds containers and virtualization."),
                Some(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(preset_bar)
                        .child(apply_preset)
                        .into_any_element(),
                ),
                &t,
            ));

        // Add a path.
        let scope_bar = segmented_bar(&t)
            .child(
                segment(
                    "per-scope-u",
                    "User (~/)",
                    !self.persist.scope_system,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.persist.scope_system = false;
                    cx.notify();
                })),
            )
            .child(
                segment(
                    "per-scope-s",
                    "System (/)",
                    self.persist.scope_system,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.persist.scope_system = true;
                    cx.notify();
                })),
            );
        let kind_bar = segmented_bar(&t)
            .child(
                segment(
                    "per-kind-d",
                    "Directory",
                    !self.persist.kind_file,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.persist.kind_file = false;
                    cx.notify();
                })),
            )
            .child(
                segment(
                    "per-kind-f",
                    "File",
                    self.persist.kind_file,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.persist.kind_file = true;
                    cx.notify();
                })),
            );
        let add_form = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(14.0))
            .child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(scope_bar)
                    .child(kind_bar),
            )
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
                            .min_w(px(220.0))
                            .flex()
                            .flex_col()
                            .child(self.persist.path_input.clone()),
                    )
                    .child(
                        btn("per-add-btn", "Add rule", BtnVariant::Suggested, false, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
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
                            })),
                    ),
            );

        let add_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "Keep another file or folder",
                Some("Bind-mount an additional directory or file from /persist"),
                Some(
                    div()
                        .w(px(230.0))
                        .flex()
                        .flex_col()
                        .child(self.persist.search_input.clone())
                        .into_any_element(),
                ),
                &t,
            ))
            .child(card(&t).child(add_form));
        interactions_noop();

        // Rule groups.
        let mut rule_sections: Vec<Div> = Vec::new();
        let total_custom = ps.user_directories.len()
            + ps.user_files.len()
            + ps.system_directories.len()
            + ps.system_files.len();
        let groups = [
            (
                "ud",
                "User directories (~/ → /persist)",
                PersistScope::User,
                PersistKind::Directory,
                ps.user_directories,
                "~/",
            ),
            (
                "uf",
                "User files (~/ → /persist)",
                PersistScope::User,
                PersistKind::File,
                ps.user_files,
                "~/",
            ),
            (
                "sd",
                "System directories (/ → /persist)",
                PersistScope::System,
                PersistKind::Directory,
                ps.system_directories,
                "",
            ),
            (
                "sf",
                "System files (/ → /persist)",
                PersistScope::System,
                PersistKind::File,
                ps.system_files,
                "",
            ),
        ];
        if total_custom == 0 && q.is_empty() {
            rule_sections.push(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(section_title(
                        "Custom rules",
                        Some("0 rules · built-in defaults remain active"),
                        None,
                        &t,
                    ))
                    .child(rows_card(
                        &t,
                        vec![row(&t)
                            .child(row_icon("folder", BadgeTone::Muted, &t))
                            .child(row_text(
                                "No custom rules",
                                "Use the form above to keep an additional folder or file across restarts.",
                                &t,
                            ))],
                    )),
            );
        }
        for (tag, title, scope, kind, items, prefix) in groups {
            let filtered: Vec<String> = items
                .into_iter()
                .filter(|it| q.is_empty() || it.to_ascii_lowercase().contains(&q))
                .collect();
            if filtered.is_empty() {
                continue;
            }
            let count = filtered.len();
            let mut rows: Vec<Div> = Vec::new();
            for (ix, item) in filtered.into_iter().enumerate() {
                let target_mp = match scope {
                    PersistScope::System => item.clone(),
                    PersistScope::User => format!("/home/{}/{}", primary_user, item),
                };
                let is_mounted = mounted.contains(&target_mp);
                let item_rm = item.clone();
                rows.push(
                    row(&t)
                        .child(row_icon("folder", BadgeTone::Muted, &t))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(180.0))
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_family("JetBrains Mono")
                                        .text_color(t.fg)
                                        .child(format!("{}{}", prefix, item)),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(t.fg_muted)
                                        .child(match scope {
                                            PersistScope::System => format!(
                                                "System · {}",
                                                if kind == PersistKind::File {
                                                    "File"
                                                } else {
                                                    "Folder"
                                                }
                                            ),
                                            PersistScope::User => format!(
                                                "Home folder · {}",
                                                if kind == PersistKind::File {
                                                    "File"
                                                } else {
                                                    "Folder"
                                                }
                                            ),
                                        }),
                                ),
                        )
                        .child(if is_mounted {
                            status_text("check-circle", "Mounted", BadgeTone::Ok, &t)
                        } else {
                            status_text("alert", "Pending reboot", BadgeTone::Warn, &t)
                        })
                        .child(
                            btn(
                                format!("per-rm-{}-{}", tag, ix),
                                "Remove",
                                BtnVariant::Flat,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let cfg = this.cfg.clone();
                                let it = item_rm.clone();
                                this.run_save(
                                    None,
                                    move || remove_persist_path(&cfg, scope, kind, &it),
                                    cx,
                                );
                            })),
                        ),
                );
            }
            rule_sections.push(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(section_title(
                        title,
                        Some(&format!("{} rule(s)", count)),
                        None,
                        &t,
                    ))
                    .child(rows_card(&t, rows)),
            );
        }
        if !q.is_empty() && rule_sections.is_empty() {
            rule_sections.push(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(section_title("Custom rules", Some("0 matching rules"), None, &t))
                    .child(rows_card(
                        &t,
                        vec![row(&t)
                            .child(row_icon("search", BadgeTone::Muted, &t))
                            .child(row_text(
                                "No matching rules",
                                "Clear the filter to view all custom persistence rules.",
                                &t,
                            ))],
                    )),
            );
        }

        // Built-in ledger.
        let ledger_path = std::env::var("STRATA_PERSISTENCE_JSON")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/etc/strata/persistence.json"));
        let toggle_label = if self.persist.show_builtins {
            "Hide"
        } else {
            "Show"
        };
        let ledger_button = btn(
            "per-toggle-builtins",
            toggle_label,
            BtnVariant::Regular,
            false,
            &t,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.persist.show_builtins = !this.persist.show_builtins;
            cx.notify();
        }))
        .into_any_element();

        let mut builtin_rows: Vec<Div> = Vec::new();
        if self.persist.show_builtins {
            if let Some(ledger) = self.persist.builtin_ledger.as_ref() {
                for (title, key, prefix) in [
                    ("Built-in system directories", "systemDirectories", ""),
                    ("Built-in system files", "systemFiles", ""),
                    ("Built-in user directories", "userDirectories", "~/"),
                    ("Built-in user files", "userFiles", "~/"),
                ] {
                    let items: Vec<String> = ledger
                        .get_string_list(&[key])
                        .into_iter()
                        .filter(|it| q.is_empty() || it.to_ascii_lowercase().contains(&q))
                        .collect();
                    if !items.is_empty() {
                        builtin_rows.push(
                            row(&t)
                                .items_start()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.fg_secondary)
                                        .child(format!("{} · {} path(s)", title, items.len())),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .min_w(px(0.0))
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .gap(px(6.0))
                                        .children(items.into_iter().map(|it| {
                                            div()
                                                .font_family("JetBrains Mono")
                                                .text_size(px(11.0))
                                                .text_color(t.fg_muted)
                                                .child(format!("{}{}", prefix, it))
                                        })),
                                ),
                        );
                    }
                }
            } else {
                builtin_rows.push(
                    row(&t).child(row_text(
                        "Ledger not present on this host",
                        format!(
                            "{} is available on booted StrataOS systems.",
                            ledger_path.display()
                        ),
                        &t,
                    )),
                );
            }
            if builtin_rows.is_empty() {
                builtin_rows.push(
                    row(&t).child(row_text(
                        "No built-in rules match",
                        "Clear the filter above to view every system default.",
                        &t,
                    )),
                );
            }
        }

        let mut ledger_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "Files saved automatically",
                Some("System defaults from /etc/strata/persistence.json"),
                Some(ledger_button),
                &t,
            ));
        if self.persist.show_builtins {
            ledger_section = ledger_section.child(rows_card(&t, builtin_rows));
        }

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(intro_text)
            .child(zones)
            .child(preset_section)
            .child(add_section)
            .children(rule_sections)
            .child(ledger_section)
            .into_any_element()
    }
}

fn interactions_noop() {}
