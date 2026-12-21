//! Updates and rollback (`lifecycle`).

use super::design_system::{
    btn, btn_click, checkbox_row, progress_bar, row, row_icon, row_text, rows_card, section_title,
    segmented_bar, status_badge, status_card, status_text, stepper, BadgeTone, BtnVariant,
};
use super::state::{ConfirmAction, WorkerMsg};
use super::StrataApp;
use crate::hardware::read_mount_usage;
use crate::lifecycle::{
    build_and_preview_closure, diff_system_generations, list_generations, update_flake_inputs,
};
use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, Window};
use std::path::Path;

impl StrataApp {
    pub(super) fn refresh_lifecycle_state(&mut self, cx: &mut Context<Self>) {
        self.lifecycle.nix_mount = read_mount_usage(Path::new("/nix"));
        self.lifecycle.generations = list_generations();
        cx.notify();
    }

    pub(super) fn render_page_lifecycle(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;

        let build_actions = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(
                btn(
                    "lc-direct-rb",
                    "Rebuild without preview",
                    BtnVariant::Regular,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    let boot_only = this.lifecycle.boot_only;
                    let target = this.cfg.flake_dir.value.display().to_string();
                    this.open_confirm(
                        "Confirm system rebuild",
                        format!(
                            "Run nixos-rebuild {} directly against {}?",
                            if boot_only { "boot" } else { "switch" },
                            target
                        ),
                        None,
                        "Rebuild now",
                        false,
                        ConfirmAction::DirectRebuild { boot_only },
                        cx,
                    );
                })),
            )
            .child(
                btn("lc-preview-rb", "Build preview", BtnVariant::Suggested, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        let cfg = this.cfg.clone();
                        let boot_only = this.lifecycle.boot_only;
                        this.spawn_worker(
                            "Building system closure for diff preview...",
                            move |tx| {
                                let res = build_and_preview_closure(&cfg, boot_only, &mut |ev| {
                                    let _ = tx.send(WorkerMsg::Progress(ev));
                                });
                                match res {
                                    Ok(prev) => {
                                        let _ = tx.send(WorkerMsg::PreviewReady(prev));
                                    }
                                    Err(e) => {
                                        let _ = tx.send(WorkerMsg::Finished {
                                            ok: false,
                                            summary: e,
                                        });
                                    }
                                }
                            },
                            cx,
                        );
                    }),
                ),
            )
            .into_any_element();

        let (pending_title, pending_text, pending_tone, pending_icon) = match self
            .cached_shell
            .as_ref()
            .and_then(|s| s.diff.as_ref().ok())
            .map(|d| (d.pending_state, d.changes.len()))
        {
            Some((crate::lifecycle::PendingState::RebuildNeeded, n)) => (
                format!("{} change{} ready to apply", n.max(1), if n.max(1) == 1 { "" } else { "s" }),
                "Build a preview to see which packages and services will change before you switch.",
                BadgeTone::Info,
                "updates",
            ),
            Some((crate::lifecycle::PendingState::RebootRequired, _)) => (
                "Restart to finish applying changes".into(),
                "A new system version is staged for the next boot.",
                BadgeTone::Warn,
                "power",
            ),
            Some((crate::lifecycle::PendingState::Synced, _)) => (
                "System is up to date".into(),
                "Your running system matches your saved configuration.",
                BadgeTone::Ok,
                "check-circle",
            ),
            _ => (
                "Build a preview before switching".into(),
                "Review the closure diff so you know what will change. A preview does not modify the running system.",
                BadgeTone::Info,
                "updates",
            ),
        };
        let hero = status_card(
            pending_icon,
            pending_tone,
            pending_title,
            pending_text,
            None,
            &t,
        );

        let build_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "Apply your changes",
                Some("Preview first, or rebuild directly when you already know the result."),
                Some(build_actions),
                &t,
            ))
            .child(rows_card(
                &t,
                vec![
                    row(&t)
                        .child(row_icon("power", BadgeTone::Muted, &t))
                        .child(row_text(
                            "Stage for next boot only",
                            "Use --boot instead of switching the running session",
                            &t,
                        ))
                        .child(checkbox_row(
                            "lc-boot-chk",
                            self.lifecycle.boot_only,
                            "",
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.lifecycle.boot_only = !this.lifecycle.boot_only;
                                cx.notify();
                            }),
                        )),
                    row(&t)
                        .child(row_icon("updates", BadgeTone::Info, &t))
                        .child(row_text(
                            "Update flake.lock inputs",
                            "Refresh all unlocked inputs (nixpkgs, disko) in a writable development checkout",
                            &t,
                        ))
                        .child(btn_click(
                            "lc-update-flake",
                            "Update flake.lock",
                            BtnVariant::Regular,
                            self.worker_busy,
                            &t,
                            cx.listener(|this, _, _, cx| {
                                let cfg = this.cfg.clone();
                                this.run_with_progress(
                                    "Updating flake.lock inputs",
                                    move |on_progress| update_flake_inputs(&cfg, on_progress),
                                    cx,
                                );
                            }),
                        )),
                ],
            ));

        let active_gen = self
            .lifecycle
            .generations
            .iter()
            .find(|g| g.current)
            .map(|g| (g.generation, g.store_path.clone()));

        let can_rollback = self.lifecycle.generations.len() >= 2;
        let gen_header_action = btn_click(
            "lc-rb-prev",
            "Roll back one version",
            BtnVariant::Danger,
            !can_rollback,
            &t,
            cx.listener(|this, _, _, cx| {
                this.open_confirm(
                    "Confirm system rollback",
                    "Roll back to the previous NixOS system generation and switch immediately?",
                    None,
                    "Roll back now",
                    true,
                    ConfirmAction::RollbackSystem { generation: None },
                    cx,
                );
            }),
        )
        .into_any_element();

        let gens_section = {
            let mut rows: Vec<Div> = Vec::new();
            if self.lifecycle.generations.is_empty() {
                rows.push(
                    row(&t)
                        .child(row_icon("history", BadgeTone::Muted, &t))
                        .child(row_text(
                            "No previous versions",
                            "No NixOS profile links were found under /nix/var/nix/profiles.",
                            &t,
                        )),
                );
            } else {
                for g in self.lifecycle.generations.iter().rev() {
                    let g_id = g.generation;
                    let g_store = g.store_path.clone();
                    let mut actions = div().flex().flex_row().flex_wrap().items_center().gap(px(6.0));
                    if g.current {
                        actions = actions.child(status_badge("Active", BadgeTone::Ok, &t));
                    } else {
                        if let Some((cur_id, cur_store)) = active_gen.as_ref() {
                            let gs = g_store.clone();
                            let cs = cur_store.clone();
                            let cur_id = *cur_id;
                            actions = actions.child(
                                btn(
                                    format!("lc-diff-{}", g_id),
                                    "Diff vs active",
                                    BtnVariant::Regular,
                                    false,
                                    &t,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let gs2 = gs.clone();
                                    let cs2 = cs.clone();
                                    this.trigger_async_info_modal(
                                        &format!(
                                            "System generation diff · Gen {} → active Gen {}",
                                            g_id, cur_id
                                        ),
                                        &format!(
                                            "Closure delta from Gen {} to Gen {}",
                                            g_id, cur_id
                                        ),
                                        move || diff_system_generations(&gs2, &cs2),
                                        cx,
                                    );
                                })),
                            );
                        }
                        actions = actions.child(
                            btn(
                                format!("lc-act-{}", g_id),
                                "Activate",
                                BtnVariant::Flat,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_confirm(
                                    "Activate system generation",
                                    format!("Switch the running system to generation {}?", g_id),
                                    None,
                                    "Activate",
                                    true,
                                    ConfirmAction::RollbackSystem {
                                        generation: Some(g_id),
                                    },
                                    cx,
                                );
                            })),
                        );
                    }
                    let mut sub = String::new();
                    if !g.created_utc.is_empty() {
                        sub.push_str(&g.created_utc);
                    }
                    if !g.nixos_label.is_empty() {
                        if !sub.is_empty() {
                            sub.push_str(" · ");
                        }
                        sub.push_str(&g.nixos_label);
                    }
                    if sub.is_empty() {
                        sub = "System generation".to_string();
                    }
                    let _ = &g_store;
                    rows.push(
                        row(&t)
                            .child(row_icon(
                                if g.current { "check-circle" } else { "history" },
                                if g.current { BadgeTone::Ok } else { BadgeTone::Muted },
                                &t,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(200.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.fg)
                                            .child(format!("Generation {}", g.generation)),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .min_w(px(0.0))
                                            .text_size(px(11.5))
                                            .line_height(px(16.0))
                                            .text_color(t.fg_muted)
                                            .child(sub),
                                    ),
                            )
                            .child(actions),
                    );
                }
            }
            div()
                .w_full()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(section_title(
                    "Generations",
                    Some("Immutable system versions under /nix/var/nix/profiles"),
                    Some(gen_header_action),
                    &t,
                ))
                .child(rows_card(&t, rows))
        };

        // Storage cleanup expander content.
        let mut gc_rows: Vec<Div> = Vec::new();
        if let Some(nix_m) = self.lifecycle.nix_mount.as_ref() {
            gc_rows.push(
                row(&t)
                    .child(row_icon("archive", BadgeTone::Info, &t))
                    .child(row_text(
                        "Nix store",
                        format!(
                            "{:.1} GiB used of {:.1} GiB · {:.1} GiB free",
                            nix_m.used_gib, nix_m.total_gib, nix_m.avail_gib
                        ),
                        &t,
                    ))
                    .child(
                        div()
                            .w(px(120.0))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap(px(5.0))
                            .child(status_text(
                                "info",
                                format!("{}% used", nix_m.used_percent),
                                if nix_m.used_percent >= 85 {
                                    BadgeTone::Warn
                                } else {
                                    BadgeTone::Ok
                                },
                                &t,
                            ))
                            .child(progress_bar(
                                nix_m.used_percent as f32 / 100.0,
                                Some(nix_m.used_percent),
                                &t,
                            )),
                    ),
            );
        }
        gc_rows.push(
            row(&t)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(180.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Retention"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(t.fg_muted)
                                .child("The active generation is always preserved."),
                        ),
                )
                .child(
                    segmented_bar(&t)
                        .child(
                            super::design_system::segment(
                                "lc-gc-m0",
                                "Keep by count",
                                self.lifecycle.clean_mode == 0,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.lifecycle.clean_mode = 0;
                                cx.notify();
                            })),
                        )
                        .child(
                            super::design_system::segment(
                                "lc-gc-m1",
                                "Keep by age",
                                self.lifecycle.clean_mode == 1,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.lifecycle.clean_mode = 1;
                                cx.notify();
                            })),
                        ),
                ),
        );
        gc_rows.push(
            row(&t).child(if self.lifecycle.clean_mode == 0 {
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(row_text(
                        "Keep recent generations",
                        "Older generations beyond this count will be removed",
                        &t,
                    ))
                    .child(stepper(
                        "lc-gc-keep",
                        self.lifecycle.clean_keep,
                        "generations",
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.lifecycle.clean_keep = (this.lifecycle.clean_keep - 1).max(1);
                            cx.notify();
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.lifecycle.clean_keep =
                                (this.lifecycle.clean_keep + 1).min(200);
                            cx.notify();
                        }),
                    ))
                    .into_any_element()
            } else {
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Remove generations older than"),
                    )
                    .child(self.lifecycle.clean_since.clone())
                    .into_any_element()
            }),
        );
        gc_rows.push(
            row(&t)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(checkbox_row(
                            "lc-gc-opt",
                            self.lifecycle.clean_optimise,
                            "Optimise store (hardlink deduplicate)",
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.lifecycle.clean_optimise = !this.lifecycle.clean_optimise;
                                cx.notify();
                            }),
                        )),
                )
                .child(
                    btn("lc-gc-run", "Remove old versions", BtnVariant::Danger, false, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let mode = this.lifecycle.clean_mode;
                            let keep = this.lifecycle.clean_keep.max(1) as usize;
                            let since =
                                this.lifecycle.clean_since.read(cx).text().trim().to_string();
                            if mode == 1 && since.is_empty() {
                                this.set_status(
                                    false,
                                    "Enter a retention duration (e.g. 14d, 30d) before pruning.",
                                    cx,
                                );
                                return;
                            }
                            let optimise = this.lifecycle.clean_optimise;
                            let msg = if mode == 0 {
                                format!(
                                    "Delete old generations beyond the newest {} (current generation preserved) and collect Nix store garbage?",
                                    keep
                                )
                            } else {
                                format!(
                                    "Delete generations older than '{}' (current generation preserved) and collect Nix store garbage?",
                                    since
                                )
                            };
                            this.open_confirm(
                                "Confirm storage cleanup",
                                msg,
                                None,
                                "Remove old versions",
                                true,
                                ConfirmAction::CleanSystem {
                                    mode,
                                    keep_count: keep,
                                    since,
                                    optimise,
                                },
                                cx,
                            );
                        })),
                ),
        );
        let gc_content = rows_card(&t, gc_rows).into_any_element();

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(hero)
            .child(build_section)
            .child(gens_section)
            .child(self.details(
                "cleanup",
                "Free up space by removing old versions",
                gc_content,
                cx,
            ))
            .into_any_element()
    }
}
