//! Workspace 2: System Lifecycle (`lifecycle`).

use super::design_system::{
    badge, btn, btn_click, checkbox, code_pill, empty_state, list_row, number_stepper, page_header,
    panel, section_header, split_two_col, BadgeTone, BtnVariant,
};
use super::state::{ConfirmAction, WorkerMsg};
use super::StrataApp;
use crate::autonomy::{assess_deployment_risk, RiskTier};
use crate::hardware::read_mount_usage;
use crate::lifecycle::{
    build_and_preview_closure, check_flake_inputs, diff_system_generations, list_generations,
    update_flake_lock,
};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};
use std::path::Path;

impl StrataApp {
    pub(super) fn refresh_lifecycle_state(&mut self, cx: &mut Context<Self>) {
        self.lifecycle.nix_mount = read_mount_usage(Path::new("/nix"));
        self.lifecycle.flake_inputs = check_flake_inputs(&self.cfg).unwrap_or_default();
        self.lifecycle.generations = list_generations();
        cx.notify();
    }

    pub(super) fn render_page_lifecycle(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;

        let build_btns = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .child(
                btn(
                    "lc-direct-rb",
                    "Direct Rebuild",
                    BtnVariant::Tonal,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    let boot_only = this.lifecycle.boot_only;
                    let target = this.cfg.flake_dir.value.display().to_string();
                    this.open_confirm(
                        "Confirm System Rebuild",
                        format!(
                            "Run nixos-rebuild {} directly against {}?",
                            if boot_only { "boot" } else { "switch" },
                            target
                        ),
                        None,
                        "Rebuild Now",
                        false,
                        ConfirmAction::DirectRebuild { boot_only },
                        cx,
                    );
                })),
            )
            .child(
                btn(
                    "lc-preview-rb",
                    "Build & Preview Closure Diff",
                    BtnVariant::Primary,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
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
                })),
            )
            .into_any_element();

        let build_panel = panel(&t)
            .child(section_header(
                "Build & Activate NixOS Generation",
                Some("Preview builds the closure first and shows exact package diffs before switching."),
                Some(build_btns),
                &t,
            ))
            .child(checkbox(
                "lc-boot-chk",
                self.lifecycle.boot_only,
                "Stage for next boot only (--boot) instead of live switching current session",
                &t,
                cx.listener(|this, _, _, cx| {
                    this.lifecycle.boot_only = !this.lifecycle.boot_only;
                    cx.notify();
                }),
            ));

        // Left: Generations Timeline
        let active_gen = self
            .lifecycle
            .generations
            .iter()
            .find(|g| g.current)
            .map(|g| (g.generation, g.store_path.clone()));

        let gens_body: AnyElement = if self.lifecycle.generations.is_empty() {
            empty_state(
                "No System Generations",
                "No NixOS profile links found under /nix/var/nix/profiles.",
                &t,
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(self.lifecycle.generations.iter().rev().map(|g| {
                    let g_id = g.generation;
                    let g_store = g.store_path.clone();
                    list_row(&t)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(200.0))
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
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(t.fg)
                                                .child(format!("Gen {}", g.generation)),
                                        )
                                        .when(!g.created_utc.is_empty(), |d| {
                                            d.child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(t.fg_muted)
                                                    .child(g.created_utc.clone()),
                                            )
                                        })
                                        .when(!g.nixos_label.is_empty(), |d| {
                                            d.child(code_pill(g.nixos_label.clone(), &t))
                                        }),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .font_family("JetBrains Mono")
                                        .text_size(px(11.0))
                                        .text_color(t.fg_muted)
                                        .child(g.store_path.clone()),
                                ),
                        )
                        .child({
                            let mut act_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                            if g.current {
                                act_row = act_row.child(badge("ACTIVE", BadgeTone::Ok, &t));
                            } else {
                                if let Some((cur_id, cur_store)) = active_gen.as_ref() {
                                    let gs = g_store.clone();
                                    let cs = cur_store.clone();
                                    let cur_id = *cur_id;
                                    act_row = act_row.child(
                                        btn(
                                            format!("lc-diff-{}", g_id),
                                            "Diff vs Active",
                                            BtnVariant::Tonal,
                                            false,
                                            &t,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let gs2 = gs.clone();
                                            let cs2 = cs.clone();
                                            this.trigger_async_info_modal(
                                                &format!(
                                                    "System Generation Diff · Gen {} → Active Gen {}",
                                                    g_id, cur_id
                                                ),
                                                &format!("Closure delta from Gen {} to Gen {}", g_id, cur_id),
                                                move || diff_system_generations(&gs2, &cs2),
                                                cx,
                                            );
                                        })),
                                    );
                                }
                                act_row = act_row.child(
                                    btn(
                                        format!("lc-act-{}", g_id),
                                        "Activate",
                                        BtnVariant::Tonal,
                                        false,
                                        &t,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_confirm(
                                            "Activate System Generation",
                                            format!("Switch running system to generation {}?", g_id),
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
                            act_row
                        })
                }))
                .into_any_element()
        };

        let can_rollback = self.lifecycle.generations.len() >= 2;
        let gen_panel = panel(&t)
            .child(section_header(
                "System Generations",
                Some("Immutable NixOS generations under /nix/var/nix/profiles"),
                Some(
                    btn_click(
                        "lc-rb-prev",
                        "Rollback Previous",
                        BtnVariant::Danger,
                        !can_rollback,
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.open_confirm(
                                "Confirm System Rollback",
                                "Roll back to the previous NixOS system generation and switch immediately?",
                                None,
                                "Rollback Now",
                                true,
                                ConfirmAction::RollbackSystem { generation: None },
                                cx,
                            );
                        }),
                    )
                    .into_any_element(),
                ),
                &t,
            ))
            .child(gens_body);

        // Right Top: Flake Lockfile
        let flake_panel = panel(&t)
            .child(section_header(
                "Flake Lockfile (flake.lock)",
                Some("Pinned nixpkgs & disko revisions"),
                Some(
                    btn(
                        "lc-upd-flake",
                        "Update Inputs",
                        BtnVariant::Primary,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let cfg = this.cfg.clone();
                        let commit = this.lifecycle.commit_flake;
                        let rebuild = this.lifecycle.rebuild_after_flake;
                        this.spawn_worker(
                            "Updating flake.lock inputs...",
                            move |tx| {
                                let res = update_flake_lock(&cfg, commit, rebuild, &mut |ev| {
                                    let _ = tx.send(WorkerMsg::Progress(ev));
                                });
                                let _ = tx.send(match res {
                                    Ok(rep) => WorkerMsg::Finished {
                                        ok: true,
                                        summary: rep.summary,
                                    },
                                    Err(e) => WorkerMsg::Finished {
                                        ok: false,
                                        summary: e,
                                    },
                                });
                            },
                            cx,
                        );
                    }))
                    .into_any_element(),
                ),
                &t,
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(14.0))
                    .child(checkbox(
                        "lc-commit-chk",
                        self.lifecycle.commit_flake,
                        "Commit flake.lock to Git",
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.lifecycle.commit_flake = !this.lifecycle.commit_flake;
                            cx.notify();
                        }),
                    ))
                    .child(checkbox(
                        "lc-rebuild-chk",
                        self.lifecycle.rebuild_after_flake,
                        "Rebuild after update",
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.lifecycle.rebuild_after_flake =
                                !this.lifecycle.rebuild_after_flake;
                            cx.notify();
                        }),
                    )),
            )
            .when_some(self.lifecycle.nix_mount.as_ref(), |d, nix_m| {
                d.child(
                    list_row(&t).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(badge("NIX STORE", BadgeTone::Info, &t))
                            .child(badge(
                                format!("{}% used", nix_m.used_percent),
                                if nix_m.used_percent >= 85 {
                                    BadgeTone::Warn
                                } else {
                                    BadgeTone::Ok
                                },
                                &t,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(150.0))
                                    .text_size(px(11.5))
                                    .text_color(t.fg_muted)
                                    .child(format!(
                                        "{:.1} GiB used of {:.1} GiB ({:.1} GiB free)",
                                        nix_m.used_gib, nix_m.total_gib, nix_m.avail_gib
                                    )),
                            ),
                    ),
                )
            })
            .when(self.lifecycle.flake_inputs.is_empty(), |d| {
                d.child(empty_state(
                    "No Flake Inputs",
                    "No locked inputs discovered in flake.lock.",
                    &t,
                ))
            })
            .children(self.lifecycle.flake_inputs.iter().map(|inp| {
                list_row(&t)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .w(px(110.0))
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.fg)
                                    .child(inp.name.clone()),
                            )
                            .child(code_pill(inp.short_rev.clone(), &t)),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.fg_muted)
                            .child(format!("{}d ago", inp.age_days)),
                    )
            }));

        // Right Bottom: Store Garbage Collection
        let gc_panel = panel(&t)
            .child(section_header(
                "Store Garbage Collection",
                Some("Prune old generations & reclaim store space (active generation always preserved)."),
                None,
                &t,
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.0))
                    .child(
                        btn(
                            "lc-gc-m0",
                            "Keep Latest N Generations",
                            if self.lifecycle.clean_mode == 0 {
                                BtnVariant::ChipActive
                            } else {
                                BtnVariant::ChipIdle
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.lifecycle.clean_mode = 0;
                            cx.notify();
                        })),
                    )
                    .child(
                        btn(
                            "lc-gc-m1",
                            "Keep Since Duration",
                            if self.lifecycle.clean_mode == 1 {
                                BtnVariant::ChipActive
                            } else {
                                BtnVariant::ChipIdle
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.lifecycle.clean_mode = 1;
                            cx.notify();
                        })),
                    ),
            )
            .child(if self.lifecycle.clean_mode == 0 {
                number_stepper(
                    "lc-gc-keep",
                    self.lifecycle.clean_keep,
                    "gens",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.lifecycle.clean_keep = (this.lifecycle.clean_keep - 1).max(1);
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.lifecycle.clean_keep = (this.lifecycle.clean_keep + 1).min(200);
                        cx.notify();
                    }),
                )
            } else {
                div().w_full().child(self.lifecycle.clean_since.clone())
            })
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(checkbox(
                        "lc-gc-opt",
                        self.lifecycle.clean_optimise,
                        "Optimise store (hardlink deduplicate)",
                        &t,
                        cx.listener(|this, _, _, cx| {
                            this.lifecycle.clean_optimise = !this.lifecycle.clean_optimise;
                            cx.notify();
                        }),
                    ))
                    .child(
                        btn("lc-gc-run", "Prune & Collect", BtnVariant::Danger, false, &t)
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
                                    "Confirm Store Garbage Collection",
                                    msg,
                                    None,
                                    "Prune & Collect",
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

        let right_col = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(flake_panel)
            .child(gc_panel);

        let diff_pairs: Vec<(String, String, String)> = self
            .cached_shell
            .as_ref()
            .and_then(|s| s.diff.as_ref().ok())
            .map(|d| {
                d.changes
                    .iter()
                    .map(|c| (c.key.clone(), c.before.clone(), c.after.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let risk = assess_deployment_risk(&diff_pairs);
        let risk_tone = match risk.tier {
            RiskTier::Low => BadgeTone::Ok,
            RiskTier::Moderate => BadgeTone::Info,
            RiskTier::High => BadgeTone::Warn,
            RiskTier::Critical => BadgeTone::Err,
        };
        let mut risk_panel = panel(&t)
            .child(section_header(
                "Deployment Risk & Blast-Radius Assessment",
                Some("Evaluates pending manifest changes to recommend live switch vs staged --boot activation."),
                Some(
                    badge(
                        format!("{} ({}/100)", risk.tier.as_str().to_uppercase(), risk.score),
                        risk_tone,
                        &t,
                    )
                    .into_any_element(),
                ),
                &t,
            ))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(t.fg)
                    .child(risk.summary.clone()),
            );
        if !risk.factors.is_empty() {
            for f in risk.factors.iter().take(6) {
                risk_panel = risk_panel.child(
                    list_row(&t)
                        .child(badge(format!("+{}", f.weight), risk_tone, &t))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(11.5))
                                .text_color(t.fg_muted)
                                .child(f.detail.clone()),
                        ),
                );
            }
            if risk.recommend_boot_only && !self.lifecycle.boot_only {
                risk_panel = risk_panel.child(
                    div().flex().flex_row().child(
                        btn(
                            "lc-apply-boot-rec",
                            "Enable Recommended --boot Mode",
                            BtnVariant::Tonal,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.lifecycle.boot_only = true;
                            this.set_status(
                                true,
                                "Enabled staged --boot activation per deployment risk assessment.",
                                cx,
                            );
                        })),
                    ),
                );
            }
        }

        if let Some(av) = crate::resilience::read_activation_verify() {
            risk_panel = risk_panel.child(
                list_row(&t)
                    .child(badge(
                        if av.passed {
                            "POST-ACTIVATION OK"
                        } else {
                            "POST-ACTIVATION FAILED"
                        },
                        if av.passed {
                            BadgeTone::Ok
                        } else {
                            BadgeTone::Err
                        },
                        &t,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(11.5))
                            .text_color(t.fg_muted)
                            .child(av.summary),
                    ),
            );
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "System Lifecycle",
                "Safe single-build closure preview & activation, atomic generation rollback, flake.lock updates, and Nix store GC.",
                None,
                &t,
            ))
            .child(build_panel)
            .child(risk_panel)
            .child(split_two_col(gen_panel.into_any_element(), right_col.into_any_element()))
            .into_any_element()
    }
}
