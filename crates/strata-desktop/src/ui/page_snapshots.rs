//! Workspace 11: Btrfs Snapshots & Automated Recovery Policy (`snapshots`).

use super::design_system::{
    btn, btn_click, code_pill, empty_state, eyebrow, inset_box, kv_row, list_row, number_stepper,
    page_header, panel, section_header, split_two_col, toggle_switch, BtnVariant,
};
use super::state::ConfirmAction;
use super::StrataApp;
use crate::contract::recovery_schedules;
use crate::hardware::read_mount_usage;
use crate::snapshot::{create_snapshot, list_snapshots, snapshot_dir};
use crate::state::{
    get_recovery_policy, load_or_default_manifest, update_recovery_policy, RecoveryPolicy,
};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};
use std::path::Path;

impl StrataApp {
    pub(super) fn refresh_snapshots_state(&mut self, cx: &mut Context<Self>) {
        let doc = load_or_default_manifest(&self.cfg);
        let rec = get_recovery_policy(&doc);
        self.snapshots.rec_enable = rec.enable;
        self.snapshots.rec_schedule = rec.schedule;
        self.snapshots.rec_retention = rec.retention;
        self.snapshots.rec_min_free = rec.min_free_percent;
        self.snapshots.rec_pre_rebuild = rec.pre_rebuild_snapshot;
        self.snapshots.rec_boot_health = rec.boot_health_check;
        self.snapshots.persist_mount = read_mount_usage(Path::new("/persist"));
        self.snapshots.list = list_snapshots(&self.cfg);
        cx.notify();
    }

    pub(super) fn render_page_snapshots(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let dir_txt = snapshot_dir(&self.cfg).display().to_string();
        let cap_txt = match &self.snapshots.persist_mount {
            Some(m) => format!(
                "/persist: {:.1}/{:.1} GiB ({}% free)",
                m.used_gib,
                m.total_gib,
                100u8.saturating_sub(m.used_percent)
            ),
            None => "/persist: unmounted".into(),
        };

        let dr_pill_txt = crate::resilience::read_resilience_snapshot()
            .map(|r| {
                format!(
                    "DR {}/100 · RPO {}",
                    r.disaster_recovery.coverage_score,
                    if r.disaster_recovery.rpo_met {
                        "OK"
                    } else {
                        "GAP"
                    }
                )
            })
            .unwrap_or_else(|| "DR standby".into());

        let top_panel = panel(&t)
            .child(section_header(
                "Checkpoint Management",
                Some("Snapshots run asynchronously with automatic privilege handling"),
                Some(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(code_pill(dr_pill_txt, &t))
                        .child(code_pill(cap_txt, &t))
                        .child(code_pill(dir_txt.clone(), &t))
                        .into_any_element(),
                ),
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
                            .child(self.snapshots.label.clone()),
                    )
                    .child(
                        btn(
                            "sn-create",
                            "Create Snapshot",
                            BtnVariant::Primary,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let cfg = this.cfg.clone();
                            let label = this.snapshots.label.read(cx).text().to_string();
                            this.run_action(
                                "Creating read-only Btrfs snapshot...",
                                None,
                                true,
                                move || create_snapshot(&cfg, &label),
                                cx,
                            );
                        })),
                    ),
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
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(t.fg_muted)
                                    .child("Retain newest N snapshots:"),
                            )
                            .child(number_stepper(
                                "sn-keep",
                                self.snapshots.keep_count,
                                "",
                                &t,
                                cx.listener(|this, _, _, cx| {
                                    this.snapshots.keep_count =
                                        (this.snapshots.keep_count - 1).max(0);
                                    cx.notify();
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.snapshots.keep_count =
                                        (this.snapshots.keep_count + 1).min(200);
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(btn_click(
                        "sn-prune",
                        "Prune Oldest",
                        BtnVariant::Danger,
                        self.snapshots.list.is_empty(),
                        &t,
                        cx.listener(|this, _, _, cx| {
                            let keep = this.snapshots.keep_count.max(0) as usize;
                            this.open_confirm(
                                "Confirm Snapshot Pruning",
                                format!(
                                    "Delete oldest Btrfs snapshots beyond the newest {}?",
                                    keep
                                ),
                                None,
                                "Prune Snapshots",
                                true,
                                ConfirmAction::PruneSnapshots { keep },
                                cx,
                            );
                        }),
                    )),
            );

        let sched_sel = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(5.0))
            .children(recovery_schedules().iter().map(|&sc| {
                let active = self.snapshots.rec_schedule == sc;
                let sv = sc.to_string();
                btn(
                    format!("sn-sc-{}", sc),
                    sc,
                    if active {
                        BtnVariant::ChipActive
                    } else {
                        BtnVariant::ChipIdle
                    },
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.snapshots.rec_schedule = sv.clone();
                    cx.notify();
                }))
            }))
            .into_any_element();

        let rec_panel = panel(&t)
            .child(section_header(
                "Automated Recovery Policy",
                Some("Scheduled systemd timer, snapshot retention, and free-space guard for /persist"),
                Some(
                    btn("sn-rec-save", "Save Recovery Policy", BtnVariant::Primary, false, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let cfg = this.cfg.clone();
                            let policy = RecoveryPolicy {
                                enable: this.snapshots.rec_enable,
                                schedule: this.snapshots.rec_schedule.clone(),
                                retention: this.snapshots.rec_retention,
                                min_free_percent: this.snapshots.rec_min_free,
                                pre_rebuild_snapshot: this.snapshots.rec_pre_rebuild,
                                boot_health_check: this.snapshots.rec_boot_health,
                            };
                            this.run_save(
                                None,
                                move || update_recovery_policy(&cfg, &policy),
                                cx,
                            );
                        }))
                        .into_any_element(),
                ),
                &t,
            ))
            .child(split_two_col(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(kv_row(
                        "Automated Snapshots",
                        toggle_switch(
                            "sn-rec-en",
                            self.snapshots.rec_enable,
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.snapshots.rec_enable = !this.snapshots.rec_enable;
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row("Snapshot Schedule", sched_sel, &t))
                    .child(kv_row(
                        "Pre-Rebuild Checkpoint",
                        toggle_switch(
                            "sn-rec-pre",
                            self.snapshots.rec_pre_rebuild,
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.snapshots.rec_pre_rebuild = !this.snapshots.rec_pre_rebuild;
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Boot Health Guard",
                        toggle_switch(
                            "sn-rec-boot",
                            self.snapshots.rec_boot_health,
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.snapshots.rec_boot_health = !this.snapshots.rec_boot_health;
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .into_any_element(),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(kv_row(
                        "Retention (count)",
                        number_stepper(
                            "sn-rec-ret",
                            self.snapshots.rec_retention,
                            "",
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.snapshots.rec_retention =
                                    (this.snapshots.rec_retention - 1).max(1);
                                cx.notify();
                            }),
                            cx.listener(|this, _, _, cx| {
                                this.snapshots.rec_retention =
                                    (this.snapshots.rec_retention + 1).min(90);
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Min Free Space Guard (%)",
                        number_stepper(
                            "sn-rec-free",
                            self.snapshots.rec_min_free,
                            "%",
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.snapshots.rec_min_free =
                                    (this.snapshots.rec_min_free - 1).max(5);
                                cx.notify();
                            }),
                            cx.listener(|this, _, _, cx| {
                                this.snapshots.rec_min_free =
                                    (this.snapshots.rec_min_free + 1).min(50);
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .into_any_element(),
            ));

        let cur_restore_snap = self
            .snapshots
            .restore_snap
            .read(cx)
            .text()
            .trim()
            .to_string();
        let snaps_body: AnyElement = if self.snapshots.list.is_empty() {
            empty_state(
                "No Btrfs Snapshots Found",
                "Create a read-only checkpoint above before making major system changes.",
                &t,
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(self.snapshots.list.iter().rev().enumerate().map(|(ix, s)| {
                    let sname = s.name.clone();
                    let is_sel = cur_restore_snap == s.name;
                    list_row(&t)
                        .when(is_sel, |d| d.bg(t.panel_bg).border_color(t.primary))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(180.0))
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(code_pill(s.name.clone(), &t))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(t.fg_muted)
                                        .child(s.created_utc.clone()),
                                ),
                        )
                        .child(
                            btn(
                                format!("sn-sel-{}", ix),
                                if is_sel { "Selected ✓" } else { "Select" },
                                if is_sel {
                                    BtnVariant::Primary
                                } else {
                                    BtnVariant::Tonal
                                },
                                false,
                                &t,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.snapshots.restore_snap.update(cx, |i, cx| {
                                        i.set_text(sname.clone(), cx);
                                    });
                                    cx.notify();
                                },
                            )),
                        )
                }))
                .into_any_element()
        };

        let list_panel = panel(&t)
            .child(section_header(
                "Available Checkpoints",
                Some("Select a snapshot to populate the Restore Inspector"),
                None,
                &t,
            ))
            .child(snaps_body);

        let s_trim = self
            .snapshots
            .restore_snap
            .read(cx)
            .text()
            .trim()
            .to_string();
        let r_trim = self
            .snapshots
            .restore_path
            .read(cx)
            .text()
            .trim()
            .trim_start_matches('/')
            .to_string();
        let preview_txt = if s_trim.is_empty() || r_trim.is_empty() {
            "Select a snapshot and enter a relative path to preview.".into()
        } else {
            format!(
                "{}/{}/{}  ->  {}/{}",
                dir_txt,
                s_trim,
                r_trim,
                self.cfg.persist_root.value.display(),
                r_trim
            )
        };

        let restore_panel = panel(&t)
            .child(section_header(
                "CoW Path Restore Inspector",
                Some("Reflink-copy a file or folder from a read-only snapshot back into /persist"),
                None,
                &t,
            ))
            .child(kv_row("Source Snapshot", self.snapshots.restore_snap.clone().into_any_element(), &t))
            .child(kv_row("Relative Path", self.snapshots.restore_path.clone().into_any_element(), &t))
            .child(
                inset_box(&t)
                    .child(eyebrow("TARGET DESTINATION PREVIEW", &t))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .font_family("JetBrains Mono")
                            .text_size(px(11.5))
                            .text_color(t.fg)
                            .child(preview_txt),
                    ),
            )
            .child(
                btn("sn-restore-go", "Restore Path into /persist", BtnVariant::Danger, false, &t)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let s_name = this.snapshots.restore_snap.read(cx).text().trim().to_string();
                        let rel = this.snapshots.restore_path.read(cx).text().trim().to_string();
                        let clean_rel = rel.trim_start_matches('/').to_string();
                        if s_name.is_empty() || clean_rel.is_empty() {
                            this.set_status(
                                false,
                                "Select a snapshot and enter a relative path inside /persist before restoring.",
                                cx,
                            );
                            return;
                        }
                        let detail = format!(
                            "Source:      {}/{}/{}\nDestination: {}/{}\nMethod:      Btrfs CoW reflink copy",
                            snapshot_dir(&this.cfg).display(),
                            s_name,
                            clean_rel,
                            this.cfg.persist_root.value.display(),
                            clean_rel
                        );
                        this.open_confirm(
                            "Confirm CoW Path Restore",
                            format!("Restore '{}' from snapshot '{}'?", clean_rel, s_name),
                            Some(detail),
                            "Restore Path",
                            true,
                            ConfirmAction::RestoreSnapshotPath {
                                snapshot: s_name,
                                rel_path: clean_rel,
                            },
                            cx,
                        );
                    })),
            );

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "Btrfs Snapshots",
                "Create read-only CoW checkpoints of /persist, manage retention, and restore individual files or directories.",
                None,
                &t,
            ))
            .child(top_panel)
            .child(rec_panel)
            .child(split_two_col(list_panel.into_any_element(), restore_panel.into_any_element()))
            .into_any_element()
    }
}
