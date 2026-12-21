//! Btrfs snapshots and recovery policy (`snapshots`).

use super::design_system::{
    btn, btn_click, card, row, row_icon, row_text, rows_card, section_title,
    segment, segmented_bar, status_badge, stepper, switch, BadgeTone, BtnVariant,
};
use super::state::ConfirmAction;
use super::StrataApp;
use crate::contract::recovery_schedules;
use crate::hardware::read_mount_usage;
use crate::snapshot::{create_snapshot, list_snapshots, snapshot_dir};
use crate::state::{
    get_recovery_policy, load_or_default_manifest, update_recovery_policy, RecoveryPolicy,
};
use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, Window};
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
            None => "/persist: not mounted".into(),
        };

        let intro_text = div()
            .w_full()
            .min_w(px(0.0))
            .px(px(4.0))
            .text_size(px(13.0))
            .line_height(px(19.0))
            .text_color(t.fg_muted)
            .child(format!(
                "Snapshots are read-only checkpoints stored on the persistent volume. {}. Snapshots directory: {}.",
                cap_txt, dir_txt
            ));

        // Create + list section.
        let create_row = row(&t)
            .py(px(8.0))
            .min_h(px(46.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(200.0))
                    .child(self.snapshots.label.clone()),
            )
            .child(
                btn("sn-create", "Create snapshot", BtnVariant::Suggested, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        let cfg = this.cfg.clone();
                        let label = this.snapshots.label.read(cx).text().to_string();
                        this.run_action(
                            "Creating read-only Btrfs snapshot...",
                            None,
                            true,
                            move || create_snapshot(&cfg, &label),
                            cx,
                        );
                    }),
                ),
            );
        let prune_row = row(&t)
            .py(px(8.0))
            .min_h(px(46.0))
            .child(row_icon("trash", BadgeTone::Muted, &t))
            .child(row_text(
                "Keep the newest snapshots",
                "Older snapshots beyond this count can be removed to free space",
                &t,
            ))
            .child(stepper(
                "sn-keep",
                self.snapshots.keep_count,
                "",
                &t,
                cx.listener(|this, _, _, cx| {
                    this.snapshots.keep_count = (this.snapshots.keep_count - 1).max(0);
                    cx.notify();
                }),
                cx.listener(|this, _, _, cx| {
                    this.snapshots.keep_count = (this.snapshots.keep_count + 1).min(200);
                    cx.notify();
                }),
            ))
            .child(btn_click(
                "sn-prune",
                "Prune oldest…",
                BtnVariant::Danger,
                self.snapshots.list.is_empty(),
                &t,
                cx.listener(|this, _, _, cx| {
                    let keep = this.snapshots.keep_count.max(0) as usize;
                    this.open_confirm(
                        "Remove old snapshots?",
                        format!(
                            "Delete the oldest Btrfs snapshots beyond the newest {}?",
                            keep
                        ),
                        None,
                        "Remove snapshots",
                        true,
                        ConfirmAction::PruneSnapshots { keep },
                        cx,
                    );
                }),
            ));

        let cur_restore_snap = self
            .snapshots
            .restore_snap
            .read(cx)
            .text()
            .trim()
            .to_string();
        let mut snap_rows: Vec<Div> = Vec::new();
        if self.snapshots.list.is_empty() {
            snap_rows.push(
                row(&t)
                    .py(px(8.0))
                    .min_h(px(46.0))
                    .child(row_icon("history", BadgeTone::Muted, &t))
                    .child(row_text(
                        "No snapshots yet",
                        "Create a read-only checkpoint before making major system changes.",
                        &t,
                    )),
            );
        } else {
            for (ix, s) in self.snapshots.list.iter().rev().enumerate() {
                let sname = s.name.clone();
                let is_sel = cur_restore_snap == s.name;
                snap_rows.push(
                    row(&t)
                        .when(is_sel, |d| d.bg(t.accent_softer))
                        .child(row_icon(
                            "history",
                            if is_sel { BadgeTone::Info } else { BadgeTone::Muted },
                            &t,
                        ))
                        .child(row_text(s.name.clone(), s.created_utc.clone(), &t))
                        .when(is_sel, |d| d.child(status_badge("Selected", BadgeTone::Info, &t)))
                        .child(
                            btn(
                                format!("sn-sel-{}", ix),
                                if is_sel { "Selected" } else { "Select" },
                                if is_sel {
                                    BtnVariant::Regular
                                } else {
                                    BtnVariant::Flat
                                },
                                false,
                                &t,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.snapshots.restore_snap.update(cx, |i, cx| {
                                    i.set_text(sname.clone(), cx);
                                });
                                cx.notify();
                            })),
                        ),
                );
            }
        }
        let snapshots_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title("Snapshots", None, None, &t))
            .child(
                card(&t)
                    .child(create_row)
                    .child(div().h(px(1.0)).bg(t.border))
                    .children(snap_rows.into_iter().enumerate().map(|(ix, r)| {
                        r.when(ix > 0 || true, |d| d.border_t_1().border_color(t.border))
                    }))
                    .child(prune_row.border_t_1().border_color(t.border)),
            );

        // Restore section.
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
                "{}/{}/{}  →  {}/{}",
                dir_txt,
                s_trim,
                r_trim,
                self.cfg.persist_root.value.display(),
                r_trim
            )
        };

        let field_row = |label: &'static str, control: AnyElement, t: &crate::theme::DesignTokens| {
            div()
                .w_full()
                .min_w(px(0.0))
                .px(px(14.0))
                .py(px(8.0))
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
                .child(control)
        };
        let preview_row = row(&t)
            .items_start()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.fg_secondary)
                    .child("Destination preview"),
            )
            .child(
                div()
                    .font_family("JetBrains Mono")
                    .text_size(px(11.5))
                    .line_height(px(17.0))
                    .text_color(t.fg)
                    .child(preview_txt),
            );
        let restore_action = row(&t)
            .child(
                div()
                    .flex_1()
                    .min_w(px(200.0))
                    .text_size(px(12.0))
                    .line_height(px(17.0))
                    .text_color(t.fg_muted)
                    .child("Restoring copies the selected path from the snapshot into persistent storage."),
            )
            .child(
                btn(
                    "sn-restore-go",
                    "Restore into /persist…",
                    BtnVariant::Danger,
                    false,
                    &t,
                )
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
                        "Confirm path restore",
                        format!("Restore '{}' from snapshot '{}'?", clean_rel, s_name),
                        Some(detail),
                        "Restore path",
                        true,
                        ConfirmAction::RestoreSnapshotPath {
                            snapshot: s_name,
                            rel_path: clean_rel,
                        },
                        cx,
                    );
                })),
            );
        let restore_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "Restore a file or folder",
                Some("Bring one path from a snapshot back into persistent storage"),
                None,
                &t,
            ))
            .child(
                card(&t)
                    .child(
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
                                        "Snapshot",
                                        self.snapshots.restore_snap.clone().into_any_element(),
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
                                        "Relative path",
                                        self.snapshots.restore_path.clone().into_any_element(),
                                        &t,
                                    )),
                            ),
                    )
                    .child(preview_row.border_t_1().border_color(t.border))
                    .child(restore_action.border_t_1().border_color(t.border)),
            );

        // Recovery policy.
        let sched_bar = {
            let mut bar = segmented_bar(&t);
            for &sc in recovery_schedules() {
                let active = self.snapshots.rec_schedule == sc;
                let sv = sc.to_string();
                bar = bar.child(
                    segment(format!("sn-sc-{}", sc), sc, active, &t).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.snapshots.rec_schedule = sv.clone();
                            cx.notify();
                        },
                    )),
                );
            }
            bar
        };
        let rec_save = btn(
            "sn-rec-save",
            "Save recovery policy",
            BtnVariant::Suggested,
            false,
            &t,
        )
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
            this.run_save(None, move || update_recovery_policy(&cfg, &policy), cx);
        }))
        .into_any_element();
        let policy_rows = vec![
            row(&t)
                .py(px(8.0))
                .min_h(px(46.0))
                .child(row_icon("clock", BadgeTone::Muted, &t))
                .child(row_text(
                    "Automatic snapshots",
                    "Create a checkpoint on the selected schedule",
                    &t,
                ))
                .child(switch(
                    "sn-rec-en",
                    self.snapshots.rec_enable,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.snapshots.rec_enable = !this.snapshots.rec_enable;
                        cx.notify();
                    }),
                )),
            row(&t)
                .py(px(8.0))
                .min_h(px(46.0))
                .child(row_icon("updates", BadgeTone::Muted, &t))
                .child(row_text(
                    "Before system updates",
                    "Create a checkpoint before every rebuild",
                    &t,
                ))
                .child(switch(
                    "sn-rec-pre",
                    self.snapshots.rec_pre_rebuild,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.snapshots.rec_pre_rebuild = !this.snapshots.rec_pre_rebuild;
                        cx.notify();
                    }),
                )),
            row(&t)
                .py(px(8.0))
                .min_h(px(46.0))
                .child(row_icon("shield", BadgeTone::Muted, &t))
                .child(row_text(
                    "Boot health guard",
                    "Keep a healthy fallback when a new generation fails to boot",
                    &t,
                ))
                .child(switch(
                    "sn-rec-boot",
                    self.snapshots.rec_boot_health,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.snapshots.rec_boot_health = !this.snapshots.rec_boot_health;
                        cx.notify();
                    }),
                )),
            row(&t)
                .py(px(8.0))
                .min_h(px(46.0))
                .child(row_icon("history", BadgeTone::Muted, &t))
                .child(row_text(
                    "Schedule",
                    "How often automatic snapshots run",
                    &t,
                ))
                .child(sched_bar),
            row(&t)
                .py(px(8.0))
                .min_h(px(46.0))
                .child(row_icon("archive", BadgeTone::Muted, &t))
                .child(row_text(
                    "Retention count",
                    "Number of scheduled snapshots to keep",
                    &t,
                ))
                .child(stepper(
                    "sn-rec-ret",
                    self.snapshots.rec_retention,
                    "",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.snapshots.rec_retention = (this.snapshots.rec_retention - 1).max(1);
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.snapshots.rec_retention =
                            (this.snapshots.rec_retention + 1).min(90);
                        cx.notify();
                    }),
                )),
            row(&t)
                .py(px(8.0))
                .min_h(px(46.0))
                .child(row_icon("disk", BadgeTone::Muted, &t))
                .child(row_text(
                    "Minimum free space",
                    "Pause automatic snapshots when free space drops below this",
                    &t,
                ))
                .child(stepper(
                    "sn-rec-free",
                    self.snapshots.rec_min_free,
                    "%",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.snapshots.rec_min_free = (this.snapshots.rec_min_free - 1).max(5);
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.snapshots.rec_min_free = (this.snapshots.rec_min_free + 1).min(50);
                        cx.notify();
                    }),
                )),
        ];
        let policy_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "Recovery policy",
                Some("Scheduled checkpoints, retention, and safety guards for /persist"),
                Some(rec_save),
                &t,
            ))
            .child(rows_card(&t, policy_rows));

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(intro_text)
            .child(snapshots_section)
            .child(policy_section)
            .child(restore_section)
            .into_any_element()
    }
}
