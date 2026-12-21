//! Async Background Orchestration, Event-Driven Workers (`async_channel`),
//! and Native File-Portal Prompts for `StrataApp`.

use crate::installer::run_preflight;
use crate::packages::{search_nixpkgs, verify_declared_packages};
use crate::state::{
    export_manifest_to_file, export_packages_to_file, export_profile_bundle_to_file,
    import_manifest_from_file, import_packages_from_file, import_profile_bundle_from_file,
    list_packages, load_or_default_manifest, SaveOutcome, StateError,
};
use gpui::{AppContext, Context, Entity, PathPromptOptions};
use std::path::PathBuf;
use std::time::Duration;

use super::state::{ModalState, PathTarget, WorkerMsg};
use super::text_input::{TextInput, TextInputEvent};
use super::StrataApp;

/// Blocking-friendly sender handle passed to background worker closures, backed by
/// an event-driven `async_channel::Sender` that wakes GPUI's async task immediately
/// without periodic polling timers.
#[derive(Clone)]
pub struct WorkerTx(async_channel::Sender<WorkerMsg>);

impl WorkerTx {
    pub fn send(&self, msg: WorkerMsg) -> Result<(), Box<async_channel::SendError<WorkerMsg>>> {
        self.0.send_blocking(msg).map_err(Box::new)
    }
}

impl StrataApp {
    pub(super) fn run_with_progress<F>(&mut self, title: &str, task: F, cx: &mut Context<Self>)
    where
        F: FnOnce(&mut dyn FnMut(crate::ProgressEvent)) -> Result<String, String> + Send + 'static,
    {
        self.spawn_worker(
            title,
            move |tx| {
                let result = task(&mut |event| {
                    let _ = tx.send(WorkerMsg::Progress(event));
                });
                let (ok, summary) = match result {
                    Ok(message) => (true, message),
                    Err(error) => (false, error),
                };
                let _ = tx.send(WorkerMsg::Finished { ok, summary });
            },
            cx,
        );
    }

    pub fn run_save<F>(
        &mut self,
        clear_target: Option<Entity<TextInput>>,
        op: F,
        cx: &mut Context<Self>,
    ) where
        F: FnOnce() -> Result<SaveOutcome, StateError> + Send + 'static,
    {
        self.run_bg(op, move |this, res, cx| this.finish_save(clear_target, res, cx), cx);
    }

    pub(super) fn finish_save(
        &mut self,
        clear_target: Option<Entity<TextInput>>,
        res: Result<SaveOutcome, StateError>,
        cx: &mut Context<Self>,
    ) {
        match res {
            Ok(out) => {
                if let Some(ent) = clear_target {
                    ent.update(cx, |i, cx| i.clear(cx));
                }
                self.mark_all_dirty();
                self.refresh_shell_snapshot(cx);
                let p = self.active_page.clone();
                self.refresh_page_state(&p, true, cx);
                self.set_status(true, out.message, cx);
            }
            Err(e) => {
                let msg = e.to_string();
                self.set_status(false, msg, cx);
            }
        }
    }

    pub fn run_action<F>(
        &mut self,
        status_label: &str,
        apply_palette: Option<String>,
        refresh_pages: bool,
        op: F,
        cx: &mut Context<Self>,
    ) where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        self.set_status(true, status_label, cx);
        self.run_bg(
            op,
            move |this, res, cx| match res {
                Ok(msg) => {
                    if let Some(pal) = apply_palette {
                        this.update_tokens(&pal, cx);
                    }
                    if refresh_pages {
                        this.mark_all_dirty();
                        this.refresh_shell_snapshot(cx);
                        let p = this.active_page.clone();
                        this.refresh_page_state(&p, true, cx);
                    }
                    this.set_status(true, msg, cx);
                }
                Err(e) => {
                    this.set_status(false, e, cx);
                }
            },
            cx,
        );
    }

    pub fn run_bg<T, W, A>(&mut self, work: W, apply: A, cx: &mut Context<Self>)
    where
        T: Send + 'static,
        W: FnOnce() -> T + Send + 'static,
        A: FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    {
        cx.spawn(async move |this, cx| {
            let res = cx.background_spawn(async move { work() }).await;
            let _ = this.update(cx, |app, cx| {
                apply(app, res, cx);
            });
        })
        .detach();
    }

    pub fn trigger_async_diagnostics(
        &mut self,
        strict: bool,
        scan_unpersisted: bool,
        auto_fix: bool,
        status_msg: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if self.diag.loading {
            return;
        }
        self.diag.loading = true;
        self.append_console_line(if auto_fix {
            "Running auto-remediation & diagnostics..."
        } else if strict {
            "Running strict audit..."
        } else {
            "Running diagnostics..."
        });
        let cfg = self.cfg.clone();
        let done_msg = status_msg.map(str::to_string);
        let quiet = status_msg.is_none() && !strict && !auto_fix;
        let refresh_after = auto_fix;
        cx.notify();
        self.run_bg(
            move || crate::doctor::run_diagnostics(&cfg, scan_unpersisted, auto_fix),
            move |this, report, cx| {
                this.diag.loading = false;
                this.diag.report = Some(report.clone());
                if refresh_after {
                    this.mark_all_dirty();
                    this.refresh_shell_snapshot(cx);
                }
                if let Some(m) = done_msg {
                    if report.fail_count == 0 {
                        this.set_status(true, m, cx);
                    } else {
                        this.set_status(
                            false,
                            format!(
                                "Diagnostics complete: {} ok · {} warn · {} fail",
                                report.ok_count, report.warn_count, report.fail_count
                            ),
                            cx,
                        );
                    }
                } else if quiet {
                    this.append_console_line(&format!(
                        "Diagnostics complete: {} ok · {} warn · {} fail",
                        report.ok_count, report.warn_count, report.fail_count
                    ));
                    cx.notify();
                } else {
                    let msg = format!(
                        "Diagnostics complete: {} ok · {} warn · {} fail",
                        report.ok_count, report.warn_count, report.fail_count
                    );
                    this.set_status(report.fail_count == 0, msg, cx);
                }
            },
            cx,
        );
    }

    pub fn trigger_async_preflight(&mut self, msg: Option<&str>, cx: &mut Context<Self>) {
        if self.installer.loading {
            return;
        }
        self.installer.loading = true;
        let cfg = self.cfg.clone();
        let done_msg = msg.map(str::to_string);
        cx.notify();
        self.run_bg(
            move || run_preflight(&cfg),
            move |this, pf, cx| {
                this.installer.loading = false;
                this.apply_preflight_report(&pf, cx);
                if let Some(m) = done_msg {
                    this.set_status(true, m, cx);
                } else {
                    cx.notify();
                }
            },
            cx,
        );
    }

    pub fn trigger_async_info_modal<F>(
        &mut self,
        title: &str,
        subtitle: &str,
        work: F,
        cx: &mut Context<Self>,
    ) where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        let title_s = title.to_string();
        let sub_s = subtitle.to_string();
        self.set_status(true, format!("Loading {}...", title_s), cx);
        self.run_bg(
            work,
            move |this, res, cx| match res {
                Ok(body) => {
                    this.active_modal = Some(ModalState::Info {
                        title: title_s,
                        subtitle: sub_s,
                        body,
                    });
                    cx.notify();
                }
                Err(e) => this.set_status(false, e, cx),
            },
            cx,
        );
    }

    pub fn trigger_async_package_search(&mut self, cx: &mut Context<Self>) {
        let trimmed = self
            .packages
            .nix_search_input
            .read(cx)
            .text()
            .trim()
            .to_string();
        if trimmed.len() < 2 {
            self.set_status(false, "Enter at least 2 characters to search nixpkgs.", cx);
            return;
        }
        self.packages.search_seq = self.packages.search_seq.wrapping_add(1);
        let seq = self.packages.search_seq;
        self.packages.search_loading = true;
        self.packages.last_search_query = trimmed.clone();
        self.packages.last_search_error = None;
        let cfg = self.cfg.clone();
        cx.notify();
        self.run_bg(
            move || {
                search_nixpkgs(&cfg, &trimmed, 30).map(|hits| {
                    hits.into_iter().map(super::software::StoreApp::from_hit).collect::<Vec<_>>()
                })
            },
            move |this, res, cx| {
                if this.packages.search_seq != seq {
                    return;
                }
                this.packages.search_loading = false;
                match res {
                    Ok(hits) => {
                        this.packages.last_search_hits = hits;
                        this.packages.last_search_error = None;
                    }
                    Err(e) => {
                        this.packages.last_search_hits.clear();
                        this.packages.last_search_error = Some(e);
                    }
                }
                cx.notify();
            },
            cx,
        );
    }

    pub fn trigger_async_package_verify(&mut self, cx: &mut Context<Self>) {
        let doc = load_or_default_manifest(&self.cfg);
        let pkgs = list_packages(&doc);
        if pkgs.is_empty() {
            self.set_status(false, "No declared extraPackages to verify.", cx);
            return;
        }
        self.packages.verify_seq = self.packages.verify_seq.wrapping_add(1);
        let seq = self.packages.verify_seq;
        self.packages.verify_loading = true;
        let cfg = self.cfg.clone();
        self.set_status(
            true,
            format!("Verifying {} declared package attribute(s)...", pkgs.len()),
            cx,
        );
        self.run_bg(
            move || verify_declared_packages(&cfg, &pkgs),
            move |this, res, cx| {
                if this.packages.verify_seq != seq {
                    return;
                }
                this.packages.verify_loading = false;
                match res {
                    Ok(infos) => {
                        let mut issues = 0usize;
                        for info in infos {
                            if info.status.is_issue() {
                                issues += 1;
                            }
                            this.packages.verify_cache.insert(info.attr.clone(), info);
                        }
                        let msg = if issues == 0 {
                            "All declared extraPackages verified cleanly against locked nixpkgs."
                                .into()
                        } else {
                            format!(
                                "Verification flagged {} invalid or broken package attribute(s).",
                                issues
                            )
                        };
                        this.set_status(issues == 0, msg, cx);
                    }
                    Err(e) => this.set_status(false, e, cx),
                }
            },
            cx,
        );
    }

    /// Runs a long-lived background streaming operation on GPUI's background executor
    /// with event-driven `async_channel` delivery (zero 65ms busy-polling loops).
    pub fn spawn_worker<F>(&mut self, title: &str, task: F, cx: &mut Context<Self>)
    where
        F: FnOnce(WorkerTx) + Send + 'static,
    {
        if self.worker_busy {
            self.set_status(false, "A background task is already running.", cx);
            return;
        }
        self.worker_busy = true;
        self.worker_title = title.to_string();
        self.worker_detail = title.to_string();
        self.worker_progress = Some(0.0);
        self.console_expanded = true;
        self.append_console_line(&format!("=== {} ===", title));
        cx.notify();

        let is_installer_job = self.installer.job_active;
        let (tx, rx) = async_channel::unbounded::<WorkerMsg>();

        cx.background_spawn(async move {
            task(WorkerTx(tx));
        })
        .detach();

        // Only tick elapsed seconds at 1 Hz while an installer job is actively running.
        if is_installer_job {
            cx.spawn(async move |this, cx| loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let mut keep_going = false;
                let _ = this.update(cx, |app, cx| {
                    if app.installer.job_active {
                        keep_going = true;
                        if let Some(t0) = app.installer.job_started {
                            app.installer.job_elapsed_secs = Some(t0.elapsed().as_secs_f64());
                            cx.notify();
                        }
                    }
                });
                if !keep_going {
                    break;
                }
            })
            .detach();
        }

        cx.spawn(async move |this, cx| {
            let mut saw_terminal = false;
            loop {
                let first = match rx.recv().await {
                    Ok(m) => m,
                    Err(_) => {
                        if !saw_terminal {
                            let _ = this.update(cx, |app, cx| {
                                app.build_log.recording = false;
                                if app.worker_busy {
                                    app.worker_busy = false;
                                    app.worker_progress = None;
                                    app.worker_title = "Idle".into();
                                }
                                if app.installer.job_active {
                                    app.on_installer_finished_ev(
                                        false,
                                        "Background worker terminated unexpectedly before reporting completion. Check /tmp/strata-install.log.",
                                    );
                                }
                                cx.notify();
                            });
                        }
                        break;
                    }
                };

                let mut msgs = vec![first];
                while let Ok(more) = rx.try_recv() {
                    msgs.push(more);
                }

                let mut stop = false;
                let _ = this.update(cx, |app, cx| {
                    for msg in msgs {
                        match msg {
                            WorkerMsg::Progress(ev) => {
                                app.build_log.progress(&ev.phase, ev.log_line.as_deref());
                                app.worker_progress =
                                    Some((ev.percent.min(100) as f32) / 100.0);
                                app.worker_detail = format!("{} — {}", ev.phase, ev.detail);
                                if let Some(ref line) = ev.log_line {
                                    app.append_console_line(line);
                                }
                                if app.installer.job_active {
                                    app.on_installer_progress_ev(&ev);
                                }
                            }
                            WorkerMsg::PreviewReady(prev) => {
                                app.build_log.recording = false;
                                app.worker_busy = false;
                                app.worker_progress = None;
                                app.worker_title = "Idle".into();
                                let boot_only = app.lifecycle.boot_only;
                                app.active_modal = Some(ModalState::ClosurePreview {
                                    preview: prev,
                                    boot_only,
                                });
                                saw_terminal = true;
                                stop = true;
                            }
                            WorkerMsg::Finished { ok, summary } => {
                                let summary = app.build_log.finish(ok, summary);
                                let finished_title = app.worker_title.clone();
                                let applied_changes = app.pending_diff_changes();
                                app.worker_busy = false;
                                app.worker_progress = None;
                                app.worker_title = "Idle".into();
                                let was_installer_job = app.installer.job_active;
                                if was_installer_job {
                                    app.on_installer_finished_ev(ok, &summary);
                                }
                                app.mark_all_dirty();
                                app.refresh_shell_snapshot(cx);
                                let p = app.active_page.clone();
                                app.refresh_page_state(&p, true, cx);
                                if ok
                                    && !app.cfg.dry_run.value
                                    && super::workspace::is_completion_worker(&finished_title)
                                {
                                    super::workspace::record_completion(
                                        app,
                                        &finished_title,
                                        applied_changes,
                                        cx,
                                    );
                                }
                                if was_installer_job && ok {
                                    app.append_console_line(&format!(
                                        "[OK] {}",
                                        summary.replace('\n', " ")
                                    ));
                                    app.set_status(true, app.installer.job_phase.clone(), cx);
                                } else {
                                    app.set_status(ok, summary, cx);
                                }
                                saw_terminal = true;
                                stop = true;
                            }
                        }
                    }
                    cx.notify();
                });

                if stop {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn prompt_open_path(&mut self, title: &str, target: PathTarget, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(title.to_string().into()),
        });
        let title_s = title.to_string();
        cx.spawn(async move |this, cx| match rx.await {
            Ok(Ok(Some(paths))) => {
                if let Some(p) = paths.into_iter().next() {
                    let _ = this.update(cx, |app, cx| app.handle_picked_path(target, p, cx));
                }
            }
            Ok(Ok(None)) => {}
            Ok(Err(_)) | Err(_) => {
                let _ = this.update(cx, |app, cx| {
                    app.open_path_fallback_modal(&title_s, "", false, target, cx);
                });
            }
        })
        .detach();
    }

    pub fn prompt_save_path(
        &mut self,
        title: &str,
        suggested_name: &str,
        target: PathTarget,
        cx: &mut Context<Self>,
    ) {
        let dir = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let rx = cx.prompt_for_new_path(&dir, Some(suggested_name));
        let title_s = title.to_string();
        let default_path = dir.join(suggested_name).display().to_string();
        cx.spawn(async move |this, cx| match rx.await {
            Ok(Ok(Some(p))) => {
                let _ = this.update(cx, |app, cx| app.handle_picked_path(target, p, cx));
            }
            Ok(Ok(None)) => {}
            Ok(Err(_)) | Err(_) => {
                let _ = this.update(cx, |app, cx| {
                    app.open_path_fallback_modal(&title_s, &default_path, true, target, cx);
                });
            }
        })
        .detach();
    }

    fn open_path_fallback_modal(
        &mut self,
        title: &str,
        initial: &str,
        is_save: bool,
        target: PathTarget,
        cx: &mut Context<Self>,
    ) {
        let t = self.tokens;
        let input = cx
            .new(|cx| TextInput::new_with_value(cx, "/path/to/file.json", initial.to_string(), t));
        cx.subscribe(&input, move |this, _, ev: &TextInputEvent, cx| match ev {
            TextInputEvent::Changed(_) => cx.notify(),
            TextInputEvent::Submit(raw) => {
                let trimmed = raw.trim();
                this.active_modal = None;
                if !trimmed.is_empty() {
                    this.handle_picked_path(target, PathBuf::from(trimmed), cx);
                } else {
                    cx.notify();
                }
            }
        })
        .detach();
        self.active_modal = Some(ModalState::PathPrompt {
            title: title.to_string(),
            subtitle: "Desktop file portal unavailable — enter file path manually:".into(),
            is_save,
            input,
            target,
        });
        cx.notify();
    }

    pub(super) fn handle_picked_path(
        &mut self,
        target: PathTarget,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let cfg = self.cfg.clone();
        match target {
            PathTarget::ImportProfilePreset => {
                self.run_save(
                    None,
                    move || import_profile_bundle_from_file(&cfg, &path),
                    cx,
                );
            }
            PathTarget::ExportProfilePreset => {
                self.run_action(
                    "Exporting profile & feature preset...",
                    None,
                    false,
                    move || export_profile_bundle_to_file(&cfg, &path),
                    cx,
                );
            }
            PathTarget::ImportPackages => {
                self.run_save(None, move || import_packages_from_file(&cfg, &path), cx);
            }
            PathTarget::ExportPackages => {
                self.run_action(
                    "Exporting declared package list...",
                    None,
                    false,
                    move || export_packages_to_file(&cfg, &path),
                    cx,
                );
            }
            PathTarget::ImportManifest => {
                self.run_save(None, move || import_manifest_from_file(&cfg, &path), cx);
            }
            PathTarget::ExportManifest => {
                self.run_action(
                    "Exporting manifest JSON...",
                    None,
                    false,
                    move || export_manifest_to_file(&cfg, &path).map_err(|e| e.to_string()),
                    cx,
                );
            }
            PathTarget::ImportPreseed => {
                self.import_preseed_from_path(&path, cx);
            }
            PathTarget::ExportPreseed => {
                let wiz = self.read_installer_wizard_state(cx);
                let disp = path.display().to_string();
                self.run_action(
                    "Hashing password & exporting preseed JSON...",
                    None,
                    false,
                    move || {
                        wiz.export_preseed_file(&path)?;
                        Ok(format!(
                            "Exported Schema v2 preseed to {} (mode 0600, plaintext passwords omitted).",
                            disp
                        ))
                    },
                    cx,
                );
            }
        }
    }
}
