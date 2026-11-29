//! Confirmation Action Dispatch, Command Palette Filtering & Overlay Controls for `StrataApp`.

use crate::history::clear_history;
use crate::installer::{execute_install_with_elevation, execute_repair_with_elevation};
use crate::lifecycle::{cancel_closure_preview, clean_system, rebuild_direct, rollback_generation};
use crate::nix_profiles::{
    profile_remove_package, profile_rollback, profile_upgrade_packages, profile_wipe_history,
};
use crate::snapshot::{prune_snapshots, restore_snapshot_path};
use crate::state::{
    clear_monitors, clear_packages, remove_extra_user, remove_packages, reset_feature_overrides,
    restore_manifest_from_backup, set_profile, update_security_spec,
};
use gpui::{prelude::*, Context, Window};

use super::state::{ConfirmAction, ModalState, WorkerMsg, NAV_ITEMS};
use super::text_input::{TextInput, TextInputEvent};
use super::StrataApp;

impl StrataApp {
    #[allow(clippy::too_many_arguments)]
    pub fn open_confirm(
        &mut self,
        title: impl Into<String>,
        message: impl Into<String>,
        detail: Option<String>,
        confirm_label: impl Into<String>,
        danger: bool,
        action: ConfirmAction,
        cx: &mut Context<Self>,
    ) {
        self.active_modal = Some(ModalState::Confirm {
            title: title.into(),
            message: message.into(),
            detail,
            confirm_label: confirm_label.into(),
            danger,
            action,
        });
        cx.notify();
    }

    pub(super) fn execute_confirm_action(&mut self, action: ConfirmAction, cx: &mut Context<Self>) {
        let cfg = self.cfg.clone();
        match action {
            ConfirmAction::RestoreManifestBackup => {
                self.run_save(None, move || restore_manifest_from_backup(&cfg), cx);
            }
            ConfirmAction::ClearHistory => {
                let _ = clear_history();
                if let Some(ref mut sh) = self.cached_shell {
                    sh.history.clear();
                }
                self.set_status(true, "Cleared Control Center operation history.", cx);
            }
            ConfirmAction::DirectRebuild { boot_only } => {
                self.spawn_worker(
                    "Running nixos-rebuild...",
                    move |tx| {
                        let res = rebuild_direct(&cfg, boot_only, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished {
                                ok: true,
                                summary: m,
                            },
                            Err(e) => WorkerMsg::Finished {
                                ok: false,
                                summary: e,
                            },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::RollbackSystem { generation } => {
                self.spawn_worker(
                    "Rolling back system generation...",
                    move |tx| {
                        let res = rollback_generation(&cfg, generation, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished {
                                ok: true,
                                summary: m,
                            },
                            Err(e) => WorkerMsg::Finished {
                                ok: false,
                                summary: e,
                            },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::CleanSystem {
                mode,
                keep_count,
                since,
                optimise,
            } => {
                let ret = if mode == 0 {
                    crate::lifecycle::CleanRetention::KeepCount(keep_count)
                } else {
                    crate::lifecycle::CleanRetention::KeepSince(since)
                };
                self.spawn_worker(
                    "Pruning generations & Nix store...",
                    move |tx| {
                        let res = clean_system(&cfg, ret, optimise, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished {
                                ok: true,
                                summary: m,
                            },
                            Err(e) => WorkerMsg::Finished {
                                ok: false,
                                summary: e,
                            },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::AutoRemediateDrift => {
                self.trigger_async_diagnostics(true, false, true, None, cx);
            }
            ConfirmAction::RemovePackages { packages } => {
                self.run_save(None, move || remove_packages(&cfg, &packages), cx);
            }
            ConfirmAction::ClearAllPackages => {
                self.run_save(None, move || clear_packages(&cfg), cx);
            }
            ConfirmAction::UpgradeAllProfilePackages { name, path } => {
                self.spawn_worker(
                    &format!("Upgrading packages in Nix profile '{}'...", name),
                    move |tx| {
                        let res = profile_upgrade_packages(&cfg, &path, None, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished {
                                ok: true,
                                summary: m,
                            },
                            Err(e) => WorkerMsg::Finished {
                                ok: false,
                                summary: e,
                            },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::RemoveProfilePackage {
                name: _,
                path,
                element,
            } => {
                self.spawn_worker(
                    &format!("Removing '{}' from Nix profile...", element),
                    move |tx| {
                        let res = profile_remove_package(&cfg, &path, &element, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished {
                                ok: true,
                                summary: m,
                            },
                            Err(e) => WorkerMsg::Finished {
                                ok: false,
                                summary: e,
                            },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::RollbackNixProfile {
                name,
                path,
                generation,
            } => {
                self.spawn_worker(
                    &format!("Rolling back Nix profile '{}'...", name),
                    move |tx| {
                        let res = profile_rollback(&cfg, &path, generation, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished {
                                ok: true,
                                summary: m,
                            },
                            Err(e) => WorkerMsg::Finished {
                                ok: false,
                                summary: e,
                            },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::WipeProfileHistory {
                name,
                path,
                older_than,
            } => {
                self.spawn_worker(
                    &format!("Pruning history for '{}'...", name),
                    move |tx| {
                        let res =
                            profile_wipe_history(&cfg, &path, older_than.as_deref(), &mut |ev| {
                                let _ = tx.send(WorkerMsg::Progress(ev));
                            });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished {
                                ok: true,
                                summary: m,
                            },
                            Err(e) => WorkerMsg::Finished {
                                ok: false,
                                summary: e,
                            },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::SwitchToServerProfile => {
                self.run_save(None, move || set_profile(&cfg, "server"), cx);
            }
            ConfirmAction::ResetFeatureOverrides => {
                self.run_save(None, move || reset_feature_overrides(&cfg), cx);
            }
            ConfirmAction::ClearMonitors => {
                self.run_save(None, move || clear_monitors(&cfg), cx);
            }
            ConfirmAction::SaveSecurityPolicy { spec } => {
                self.run_save(None, move || update_security_spec(&cfg, &spec), cx);
            }
            ConfirmAction::RemoveExtraUser { username } => {
                self.run_save(None, move || remove_extra_user(&cfg, &username), cx);
            }
            ConfirmAction::PruneSnapshots { keep } => {
                self.run_action(
                    "Pruning old Btrfs snapshots...",
                    None,
                    true,
                    move || prune_snapshots(&cfg, keep),
                    cx,
                );
            }
            ConfirmAction::RestoreSnapshotPath { snapshot, rel_path } => {
                self.run_action(
                    "Restoring path from Btrfs snapshot...",
                    None,
                    false,
                    move || restore_snapshot_path(&cfg, &snapshot, &rel_path),
                    cx,
                );
            }
            ConfirmAction::RepairTarget { target_root } => {
                self.prepare_installer_job("Repairing Existing Target...");
                self.spawn_worker(
                    "Repairing target installation...",
                    move |tx| {
                        let res = execute_repair_with_elevation(&cfg, &target_root, &mut |ev| {
                            let _ = tx.send(WorkerMsg::Progress(ev));
                        });
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished {
                                ok: true,
                                summary: m,
                            },
                            Err(e) => WorkerMsg::Finished {
                                ok: false,
                                summary: e,
                            },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::ExecuteInstall { wiz } => {
                self.prepare_installer_job(&format!("Installing StrataOS onto {}...", wiz.disk));
                self.spawn_worker(
                    "Installing StrataOS 2.0...",
                    move |tx| {
                        let res = match wiz.to_preseed_doc() {
                            Ok(doc) => execute_install_with_elevation(
                                &cfg,
                                &doc,
                                &wiz.target_root,
                                &mut |ev| {
                                    let _ = tx.send(WorkerMsg::Progress(ev));
                                },
                            ),
                            Err(errs) => Err(errs.join("\n")),
                        };
                        let _ = tx.send(match res {
                            Ok(m) => WorkerMsg::Finished {
                                ok: true,
                                summary: m,
                            },
                            Err(e) => WorkerMsg::Finished {
                                ok: false,
                                summary: e,
                            },
                        });
                    },
                    cx,
                );
            }
            ConfirmAction::RebootSystem => {
                if self.cfg.dry_run.value {
                    self.set_status(
                        true,
                        "[Simulation Mode] Would execute `systemctl reboot`.",
                        cx,
                    );
                } else {
                    match std::process::Command::new("systemctl")
                        .arg("reboot")
                        .spawn()
                    {
                        Ok(_) => self.set_status(true, "Initiating system reboot...", cx),
                        Err(e) => self.set_status(
                            false,
                            format!("Failed to initiate reboot via `systemctl reboot`: {}", e),
                            cx,
                        ),
                    }
                }
            }
        }
    }

    pub(super) fn command_palette_rows(query: &str) -> Vec<(String, String, String, String)> {
        let q = query.trim().to_ascii_lowercase();
        let mut rows: Vec<(String, String, String, String)> = Vec::new();
        for item in NAV_ITEMS {
            let hay =
                format!("{} {} {}", item.title, item.group, item.keywords).to_ascii_lowercase();
            if q.is_empty() || hay.contains(&q) {
                rows.push((
                    item.title.to_string(),
                    item.group.to_string(),
                    format!("jump:{}", item.id),
                    item.id.to_string(),
                ));
            }
        }
        for (title, sub, action_id) in [
            (
                "Toggle Focused / All Workspaces",
                "Origin Navigation",
                "act:toggle_mode",
            ),
            (
                "Toggle Simulation (Dry-Run) Mode",
                "Safe Preview",
                "act:toggle_dry_run",
            ),
            (
                "Apply Origin Stone Theme (Dark)",
                "Origin Signature Palette",
                "act:theme_origin_stone",
            ),
            (
                "Apply Origin Linen Theme (Daylight)",
                "Origin Signature Palette",
                "act:theme_origin_linen",
            ),
            ("Run Health Audit", "Diagnostics & Drift", "act:health"),
            ("Build & Preview Closure", "System Lifecycle", "act:rebuild"),
            ("Refresh Nix Profiles", "Nix Profiles", "act:nix_profiles"),
            (
                "Hardware Preflight Scan",
                "System Installer",
                "act:preflight",
            ),
        ] {
            if q.is_empty()
                || title.to_ascii_lowercase().contains(&q)
                || sub.to_ascii_lowercase().contains(&q)
            {
                rows.push((title.into(), sub.into(), action_id.into(), action_id.into()));
            }
        }
        rows
    }

    pub(super) fn execute_palette_target(&mut self, target: &str, cx: &mut Context<Self>) {
        self.active_modal = None;
        match target {
            "act:toggle_mode" => {
                self.focused_mode = !self.focused_mode;
                self.set_status(
                    true,
                    if self.focused_mode {
                        "Switched to StrataOS Origin Focused navigation."
                    } else {
                        "Switched to All Workspaces (Advanced) navigation."
                    },
                    cx,
                );
            }
            "act:toggle_dry_run" => {
                let next = !self.cfg.dry_run.value;
                self.cfg
                    .dry_run
                    .set(next, strata_core::config::Origin::Override);
                self.set_status(
                    true,
                    if next {
                        "Simulation (Dry-Run) enabled — no files or system state will be modified."
                    } else {
                        "Simulation (Dry-Run) disabled."
                    },
                    cx,
                );
            }
            "act:theme_origin_stone" => {
                self.update_tokens("origin-stone", cx);
                let cfg = self.cfg.clone();
                self.run_action(
                    "Syncing 'origin-stone' across desktop toolkits...",
                    Some("origin-stone".into()),
                    true,
                    move || crate::theme::apply_theme(&cfg, "origin-stone", false),
                    cx,
                );
            }
            "act:theme_origin_linen" => {
                self.update_tokens("origin-linen", cx);
                let cfg = self.cfg.clone();
                self.run_action(
                    "Syncing 'origin-linen' across desktop toolkits...",
                    Some("origin-linen".into()),
                    true,
                    move || crate::theme::apply_theme(&cfg, "origin-linen", false),
                    cx,
                );
            }
            "act:health" => {
                self.switch_to_page("diagnostics", cx);
                self.trigger_async_diagnostics(false, false, false, None, cx);
            }
            "act:rebuild" => self.switch_to_page("lifecycle", cx),
            "act:nix_profiles" => {
                self.switch_to_page("nix_profiles", cx);
                self.trigger_async_nix_profiles(None, cx);
            }
            "act:preflight" => {
                self.switch_to_page("installer", cx);
                self.trigger_async_preflight(None, cx);
            }
            page => self.switch_to_page(page, cx),
        }
    }

    pub(super) fn close_active_modal(&mut self, cx: &mut Context<Self>) {
        if let Some(modal) = self.active_modal.take() {
            if let ModalState::ClosurePreview { preview, .. } = modal {
                cancel_closure_preview(&preview);
                self.set_status(true, "Discarded staged closure build.", cx);
                return;
            }
            cx.notify();
        }
    }

    pub(super) fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.installer_mode {
            return;
        }
        let t = self.tokens;
        let query =
            cx.new(|cx| TextInput::new(cx, "Type workspace name or command (Enter to run)...", t));
        cx.subscribe(&query, |this, _, ev: &TextInputEvent, cx| match ev {
            TextInputEvent::Changed(_) => cx.notify(),
            TextInputEvent::Submit(raw) => {
                let rows = Self::command_palette_rows(raw);
                if let Some((_, _, _, target)) = rows.into_iter().next() {
                    this.execute_palette_target(&target, cx);
                }
            }
        })
        .detach();
        let fh = query.read(cx).focus_handle.clone();
        self.active_modal = Some(ModalState::CommandPalette { query });
        window.focus(&fh);
        cx.notify();
    }

    pub(super) fn toggle_console(&mut self, cx: &mut Context<Self>) {
        if !self.console_visible {
            self.console_visible = true;
            self.console_expanded = true;
        } else {
            self.console_expanded = !self.console_expanded;
        }
        cx.notify();
    }
}
