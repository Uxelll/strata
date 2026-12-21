//! Confirmation Action Dispatch, Command Palette Filtering & Overlay Controls for `StrataApp`.

use crate::installer::{execute_install_with_elevation, execute_repair_with_elevation};
use crate::lifecycle::{cancel_closure_preview, clean_system, rebuild_direct, rollback_generation};
use crate::snapshot::{prune_snapshots, restore_snapshot_path};
use crate::state::{
    clear_packages, remove_extra_user, remove_packages, reset_feature_overrides,
    restore_manifest_from_backup, set_profile, update_security_spec,
};
use gpui::{prelude::*, Context, Window};

use super::state::{ConfirmAction, ModalState, NAV_ITEMS};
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
            ConfirmAction::Tack(plan) => self.save_tack(*plan, true, cx),
            ConfirmAction::Project(plan) => {
                let dry_run = cfg.dry_run.value;
                self.run_bg(
                    move || plan.apply(dry_run),
                    move |this, result, cx| {
                        this.trigger_async_devenv_scan(cx);
                        this.set_status(result.is_ok(), result.unwrap_or_else(|e| e), cx);
                    },
                    cx,
                );
            }
            ConfirmAction::AllowDirenv(plan) => {
                let dry_run = cfg.dry_run.value;
                self.run_bg(
                    move || plan.apply(dry_run),
                    move |this, result, cx| {
                        this.trigger_async_devenv_scan(cx);
                        this.set_status(result.is_ok(), result.unwrap_or_else(|e| e), cx);
                    },
                    cx,
                );
            }
            ConfirmAction::Flatpak(id, user, expected) => {
                self.run_with_progress(
                    "Installing from Flathub",
                    move |progress| {
                        if crate::state::load_manifest(&cfg.manifest_path.value)? != *expected {
                            return Err("Configuration changed. Preview again.".into());
                        }
                        let scope = crate::packages::flatpak_install_scope(&cfg, &expected)?;
                        if scope.is_user() != user {
                            return Err(
                                "Active persistence scope changed. Preview the installation again."
                                    .into(),
                            );
                        }
                        crate::packages::install_flatpak_app(
                            &id,
                            scope.is_user(),
                            cfg.dry_run.value,
                            progress,
                        )
                    },
                    cx,
                );
            }
            ConfirmAction::SavePackages(items, store, expected) => {
                self.run_save(
                    None,
                    move || crate::ui::software::apply_packages(&cfg, &items, store, &expected),
                    cx,
                );
            }
            ConfirmAction::RestoreManifestBackup => {
                self.run_save(None, move || restore_manifest_from_backup(&cfg), cx);
            }
            ConfirmAction::DirectRebuild { boot_only } => {
                self.run_with_progress(
                    "Running nixos-rebuild...",
                    move |progress| rebuild_direct(&cfg, boot_only, progress),
                    cx,
                );
            }
            ConfirmAction::RollbackSystem { generation } => {
                self.run_with_progress(
                    "Rolling back system generation...",
                    move |progress| rollback_generation(&cfg, generation, progress),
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
                self.run_with_progress(
                    "Pruning generations & Nix store...",
                    move |progress| clean_system(&cfg, ret, optimise, progress),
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
            ConfirmAction::SwitchToServerProfile => {
                self.run_save(None, move || set_profile(&cfg, "server"), cx);
            }
            ConfirmAction::ResetFeatureOverrides => {
                self.run_save(None, move || reset_feature_overrides(&cfg), cx);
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
                self.run_with_progress(
                    "Repairing target installation...",
                    move |progress| execute_repair_with_elevation(&cfg, &target_root, progress),
                    cx,
                );
            }
            ConfirmAction::ExecuteInstall { wiz } => {
                self.prepare_installer_job(&format!("Installing StrataOS onto {}...", wiz.disk));
                self.run_with_progress(
                    "Installing StrataOS 2.0...",
                    move |progress| {
                        let doc = wiz.to_preseed_doc().map_err(|errs| errs.join("\n"))?;
                        execute_install_with_elevation(&cfg, &doc, &wiz.target_root, progress)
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
            let hay = format!(
                "{} {} {} {}",
                item.id, item.title, item.group, item.keywords
            )
            .to_ascii_lowercase();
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
            ("Run diagnostics", "Diagnostics & drift", "act:health"),
            (
                "Review pending updates",
                "Updates and rollback",
                "act:rebuild",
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
        self.console_visible = false;
        match target {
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
            page => self.switch_to_page(page, cx),
        }
    }

    pub(super) fn close_active_modal(&mut self, cx: &mut Context<Self>) {
        if self.console_visible && self.active_modal.is_none() {
            self.console_visible = false;
            cx.notify();
            return;
        }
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
        if self.installer_mode || self.active_modal.is_some() {
            return;
        }
        let t = self.tokens;
        let query = cx.new(|cx| TextInput::new(cx, "Search pages and actions…", t));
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
        self.menu_open = false;
        self.sidebar_open = false;
        self.console_visible = false;
        self.active_modal = Some(ModalState::CommandPalette { query });
        window.focus(&fh);
        cx.notify();
    }

    pub(super) fn toggle_console(&mut self, cx: &mut Context<Self>) {
        // A staged closure belongs to its dialog until activation or cancellation.
        if self.active_modal.is_some() {
            return;
        }
        if !self.console_visible {
            self.menu_open = false;
            self.sidebar_open = false;
            self.console_visible = true;
            self.build_log.visible = false;
            self.console_expanded = true;
        } else {
            self.console_visible = false;
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_each_page_by_title_and_legacy_id() {
        for page in NAV_ITEMS {
            for query in [page.id, page.title] {
                let rows = StrataApp::command_palette_rows(query);
                assert!(rows.iter().any(|row| row.3 == page.id), "{query}");
            }
        }
    }
}
