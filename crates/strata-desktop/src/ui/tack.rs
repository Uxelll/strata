use super::design_system::{
    btn_click, row, rows_card, section_title, segment, segmented_bar, status_badge, switch,
    BadgeTone, BtnVariant,
};
use super::state::ConfirmAction;
use super::StrataApp;
use crate::schema::{TackRevision, TackSettings};
use crate::state::list_packages;
use crate::tack::{
    batch_check_summary, clamp_page, confirm_edit_detail, display_version, empty_filter_message,
    matches_filter, pin_install_presence, read_tack, repo_slug, tack_section_title,
    InstallPresence, TackBatchReply, TackCatalog, TackEdit, TackFilterMode, TackPin, TackPlan,
    TackRelease,
};
use gpui::{div, prelude::*, px, Context, Div, FontWeight};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Browser {
    pub page: usize,
    pub filter: TackFilterMode,
    generation: u64,
    catalog: Option<Result<TackCatalog, String>>,
    checking: Option<String>,
    batch_checking: bool,
    settings: TackSettings,
    saving: bool,
    results: HashMap<String, TackRelease>,
    known_tags: HashMap<(String, String), String>,
}

enum Lookup {
    Tags(TackRelease),
    Fetched(TackRevision),
}

impl StrataApp {
    pub(super) fn load_tack(&mut self, cx: &mut Context<Self>) {
        let generation = self.packages.tack.generation.wrapping_add(1);
        let filter = self.packages.tack.filter;
        let known_tags = std::mem::take(&mut self.packages.tack.known_tags);
        self.packages.tack = Browser { generation, filter, known_tags, ..Default::default() };
        let cfg = self.cfg.clone();
        cx.notify();
        self.run_bg(
            move || {
                let catalog = read_tack::<TackCatalog>(&cfg.flake_dir.value, &[])?;
                let doc = crate::state::load_manifest(&cfg.manifest_path.value)?;
                Ok((catalog, TackSettings::from_manifest(&doc)?))
            },
            move |this, result: Result<_, String>, cx| {
                let browser = &mut this.packages.tack;
                if browser.generation == generation {
                    browser.catalog = Some(result.map(|(catalog, settings)| {
                        browser.settings = settings;
                        catalog
                    }));
                    cx.notify();
                }
            },
            cx,
        );
    }

    pub(super) fn save_tack(&mut self, plan: TackPlan, review: bool, cx: &mut Context<Self>) {
        if self.packages.tack.saving || self.worker_busy {
            return;
        }
        self.packages.tack.saving = true;
        let generation = self.packages.tack.generation;
        let mutated_pin = plan.edit.target_pin().map(str::to_string);
        let cfg = self.cfg.clone();
        cx.notify();
        self.run_bg(
            move || plan.save(&cfg),
            move |this, result, cx| {
                this.packages.tack.saving = false;
                match result {
                    Ok((out, updated)) => {
                        if !out.dry_run {
                            if let Some(name) = &mutated_pin {
                                this.packages.tack.results.remove(name);
                            }
                            this.mark_all_dirty();
                            this.refresh_shell_snapshot(cx);
                            if review && this.active_page == "packages" && this.packages.tab == 2 {
                                this.switch_to_page("lifecycle", cx);
                            } else if this.active_page == "packages" {
                                this.dirty_pages.remove("packages");
                                this.refresh_packages_state();
                                if this.packages.tack.generation == generation {
                                    if let Some(settings) = updated {
                                        this.packages.tack.settings = settings;
                                    }
                                }
                            } else {
                                let p = this.active_page.clone();
                                this.refresh_page_state(&p, true, cx);
                            }
                        }
                        this.set_status(true, out.message, cx);
                    }
                    Err(e) => this.set_status(false, e.to_string(), cx),
                }
            },
            cx,
        );
    }

    fn edit_tack(&mut self, edit: TackEdit, cx: &mut Context<Self>) {
        let browser = &self.packages.tack;
        let Some(Ok(catalog)) = &browser.catalog else {
            return;
        };
        if browser.saving || browser.checking.is_some() || browser.batch_checking || self.worker_busy
        {
            return;
        }
        let plan = TackPlan {
            expected: browser.settings.clone(),
            snapshot: catalog.snapshot.clone(),
            edit,
        };
        if matches!(plan.edit, TackEdit::Toggle | TackEdit::Track(_, _)) {
            return self.save_tack(plan, false, cx);
        }
        let declared: HashSet<String> = list_packages(&self.cached_doc()).into_iter().collect();
        let Some((title, detail)) =
            confirm_edit_detail(&plan, catalog, &declared, &self.packages.inventory)
        else {
            return;
        };
        self.open_confirm(
            title,
            "This changes the saved source. Review the system rebuild before activation. A different source may require compilation.",
            Some(detail),
            if self.cfg.dry_run.value { "Simulate" } else { "Save and review" },
            false,
            ConfirmAction::Tack(Box::new(plan)),
            cx,
        );
    }

    fn record_release(&mut self, name: String, current_rev: &str, release: TackRelease) {
        if let Some(tag) = &release.current_tag {
            self.packages
                .tack
                .known_tags
                .insert((name.clone(), current_rev.to_string()), tag.clone());
        }
        if let (Some(tag), Some(rev)) = (&release.latest_tag, &release.rev) {
            self.packages
                .tack
                .known_tags
                .insert((name.clone(), rev.clone()), tag.clone());
        }
        self.packages.tack.results.insert(name, release);
    }

    fn check_tack(&mut self, name: String, prepare: Option<String>, cx: &mut Context<Self>) {
        let browser = &mut self.packages.tack;
        let Some(Ok(catalog)) = &browser.catalog else {
            return;
        };
        if browser.checking.is_some() || browser.batch_checking || browser.saving {
            return;
        }
        let Some(pin) = catalog.pins.iter().find(|p| p.name == name) else {
            return;
        };
        let current = browser
            .settings
            .pins
            .get(&name)
            .map_or(&pin.revision, |p| &p.current)
            .rev
            .clone();
        let generation = browser.generation;
        let snapshot = catalog.snapshot.clone();
        let flake = self.cfg.flake_dir.value.clone();
        browser.results.remove(&name);
        browser.checking = Some(name.clone());
        let target = name.clone();
        let current_for_cb = current.clone();
        cx.notify();
        self.run_bg(
            move || {
                let mut args = vec!["--check", &target, &snapshot, "--current", &current];
                if let Some(rev) = &prepare {
                    args.extend(["--prepare", rev]);
                    read_tack(&flake, &args).map(Lookup::Fetched)
                } else {
                    read_tack(&flake, &args).map(Lookup::Tags)
                }
            },
            move |this, result, cx| {
                if this.packages.tack.generation != generation {
                    return;
                }
                this.packages.tack.checking = None;
                match result {
                    Ok(Lookup::Tags(release)) => {
                        this.record_release(name, &current_for_cb, release);
                    }
                    Ok(Lookup::Fetched(next)) => {
                        if this.active_page == "packages"
                            && this.packages.tab == 2
                            && this.active_modal.is_none()
                        {
                            this.edit_tack(TackEdit::Update(name, next), cx);
                        }
                    }
                    Err(message) => {
                        this.packages.tack.results.insert(
                            name,
                            TackRelease {
                                state: "error".into(),
                                current_tag: None,
                                latest_tag: None,
                                message,
                                rev: None,
                            },
                        );
                    }
                }
                cx.notify();
            },
            cx,
        );
    }

    fn check_tracked_tack(&mut self, cx: &mut Context<Self>) {
        let browser = &mut self.packages.tack;
        let Some(Ok(catalog)) = &browser.catalog else {
            return;
        };
        if browser.checking.is_some()
            || browser.batch_checking
            || browser.saving
            || browser.settings.pins.is_empty()
        {
            return;
        }
        let targets: HashMap<String, String> = browser
            .settings
            .pins
            .iter()
            .map(|(name, sel)| (name.clone(), sel.current.rev.clone()))
            .collect();
        let Ok(targets_json) = serde_json::to_string(&targets) else {
            return;
        };
        let generation = browser.generation;
        let snapshot = catalog.snapshot.clone();
        let flake = self.cfg.flake_dir.value.clone();
        browser.batch_checking = true;
        cx.notify();
        self.run_bg(
            move || {
                read_tack::<TackBatchReply>(
                    &flake,
                    &["--check-batch", &snapshot, "--targets", &targets_json],
                )
            },
            move |this, result, cx| {
                if this.packages.tack.generation != generation {
                    return;
                }
                this.packages.tack.batch_checking = false;
                match result {
                    Ok(reply) => {
                        let total = reply.results.len();
                        let mut updates = 0usize;
                        let mut failed = 0usize;
                        for (name, rel) in reply.results {
                            if rel.rev.is_some() {
                                updates += 1;
                            } else if rel.state == "error" {
                                failed += 1;
                            }
                            if let Some(cur) = targets.get(&name) {
                                this.record_release(name, cur, rel);
                            }
                        }
                        let (ok, msg) = batch_check_summary(total, updates, failed);
                        this.set_status(ok, msg, cx);
                    }
                    Err(message) => this.set_status(false, message, cx),
                }
                cx.notify();
            },
            cx,
        );
    }

    fn tack_filter_bar(
        &self,
        total: usize,
        installed: usize,
        tracked: usize,
        updates: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let active = self.packages.tack.filter;
        let items = [
            ("tack-filter-all", format!("All ({total})"), TackFilterMode::All),
            ("tack-filter-installed", format!("Installed ({installed})"), TackFilterMode::Installed),
            ("tack-filter-tracked", format!("Tracked ({tracked})"), TackFilterMode::Tracked),
            ("tack-filter-updates", format!("Updates ({updates})"), TackFilterMode::Updates),
        ];
        items.into_iter().fold(segmented_bar(&t), |bar, (id, label, mode)| {
            bar.child(segment(id, label, active == mode, &t).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.packages.tack.filter = mode;
                    this.packages.tack.page = 0;
                    cx.notify();
                },
            )))
        })
    }

    fn render_tack_row(
        &self,
        pin: &TackPin,
        presence: InstallPresence,
        enabled: bool,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let browser = &self.packages.tack;
        let name = pin.name.clone();
        let selected = browser.settings.pins.get(&name);
        let current = selected.map_or(&pin.revision, |p| &p.current);
        let version = display_version(pin, current, &browser.known_tags);
        let checking = browser.checking.as_ref() == Some(&name)
            || (browser.batch_checking && selected.is_some());
        let mut title_row = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.fg)
                    .child(format!("{} · {} · {:.10}", name, version, current.rev)),
            );
        match presence {
            InstallPresence::Declared => {
                title_row = title_row.child(status_badge("Installed", BadgeTone::Ok, &t));
            }
            InstallPresence::Builtin => {
                title_row = title_row.child(status_badge("Built-in", BadgeTone::Ok, &t));
            }
            InstallPresence::NotInstalled if selected.is_some() => {
                title_row = title_row.child(status_badge("Not installed", BadgeTone::Warn, &t));
            }
            InstallPresence::NotInstalled => {}
        }
        if let Some(sel) = selected {
            title_row = title_row.child(status_badge("Tracked", BadgeTone::Info, &t));
            if sel.current != pin.revision {
                title_row = title_row.child(status_badge("Catalog differs", BadgeTone::Warn, &t));
            }
        }
        let details = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(title_row)
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .text_color(t.fg_muted)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(repo_slug(&pin.url).to_string()),
            )
            .when_some(browser.results.get(&name), |d, result| {
                let color = match result.state.as_str() {
                    "update" => t.accent,
                    "current" => t.success,
                    "error" => t.error,
                    _ => t.fg_secondary,
                };
                d.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(12.))
                        .line_height(px(16.0))
                        .text_color(color)
                        .child(result.message.clone()),
                )
            });
        let target = name.clone();
        let mut item = row(&t)
            .py(px(8.0))
            .min_h(px(48.0))
            .child(details)
            .child(btn_click(
                format!("check-tack-{name}"),
                if checking { "Checking…" } else { "Check tags" },
                BtnVariant::Regular,
                busy,
                &t,
                cx.listener(move |this, _, _, cx| this.check_tack(target.clone(), None, cx)),
            ));
        if enabled {
            if let Some(sel) = selected {
                if let Some(rev) = browser.results.get(&name).and_then(|r| r.rev.clone()) {
                    let target = name.clone();
                    item = item.child(btn_click(
                        format!("update-{name}"),
                        "Review update",
                        BtnVariant::Suggested,
                        busy,
                        &t,
                        cx.listener(move |this, _, _, cx| {
                            this.check_tack(target.clone(), Some(rev.clone()), cx)
                        }),
                    ));
                }
                if sel.current != pin.revision {
                    let target = name.clone();
                    let catalog_rev = pin.revision.clone();
                    item = item.child(btn_click(
                        format!("catalog-{name}"),
                        "Use catalog",
                        BtnVariant::Regular,
                        busy,
                        &t,
                        cx.listener(move |this, _, _, cx| {
                            this.edit_tack(TackEdit::Update(target.clone(), catalog_rev.clone()), cx)
                        }),
                    ));
                }
                if sel.previous.is_some() {
                    let target = name.clone();
                    item = item.child(btn_click(
                        format!("rollback-{name}"),
                        "Roll back",
                        BtnVariant::Regular,
                        busy,
                        &t,
                        cx.listener(move |this, _, _, cx| {
                            this.edit_tack(TackEdit::Rollback(target.clone()), cx)
                        }),
                    ));
                }
            }
            let (label, edit) = if selected.is_some() {
                ("Untrack", TackEdit::Remove(name.clone()))
            } else {
                ("Track", TackEdit::Track(name.clone(), pin.revision.clone()))
            };
            item = item.child(btn_click(
                format!("track-{name}"),
                label,
                BtnVariant::Flat,
                busy,
                &t,
                cx.listener(move |this, _, _, cx| this.edit_tack(edit.clone(), cx)),
            ));
        }
        item
    }

    pub(super) fn tack_browser(
        &self,
        declared: &HashSet<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        const PAGE: usize = 5;
        let t = self.tokens;
        let browser = &self.packages.tack;
        let reload = btn_click(
            "tack-reload",
            "Reload pins",
            BtnVariant::Flat,
            browser.catalog.is_none() || browser.saving || browser.batch_checking,
            &t,
            cx.listener(|this, _, _, cx| this.load_tack(cx)),
        );
        let enabled = browser.settings.enabled;
        let busy = browser.checking.is_some()
            || browser.batch_checking
            || browser.saving
            || self.worker_busy;
        let tracked_count = browser.settings.pins.len();
        let updates_count = browser.results.values().filter(|r| r.rev.is_some()).count();
        let controls = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .when(browser.catalog.as_ref().is_some_and(Result::is_ok), |d| {
                d.child(
                    switch(
                        "tack-toggle",
                        enabled,
                        &t,
                        cx.listener(|this, _, _, cx| this.edit_tack(TackEdit::Toggle, cx)),
                    )
                    .when(busy, |d| d.opacity(0.48).cursor_default()),
                )
                .when(enabled && tracked_count > 0, |d| {
                    d.child(btn_click(
                        "tack-check-tracked",
                        if browser.batch_checking {
                            "Checking…"
                        } else {
                            "Check tracked"
                        },
                        BtnVariant::Regular,
                        busy,
                        &t,
                        cx.listener(|this, _, _, cx| this.check_tracked_tack(cx)),
                    ))
                })
                .child(btn_click(
                    "tack-rebuild",
                    "Review rebuild",
                    BtnVariant::Flat,
                    busy,
                    &t,
                    cx.listener(|this, _, _, cx| this.switch_to_page("lifecycle", cx)),
                ))
            })
            .child(reload);
        let title_str = tack_section_title(enabled, tracked_count, updates_count);
        let section = div().w_full().flex().flex_col().child(section_title(
            title_str,
            Some("Tracking changes sources after a rebuild. It does not install apps."),
            Some(controls.into_any_element()),
            &t,
        ));
        let catalog = match &browser.catalog {
            None => return section.child(row(&t).child("Loading pins…")),
            Some(Err(message)) => return section.child(row(&t).child(message.clone())),
            Some(Ok(catalog)) => catalog,
        };
        let builtins = &self.packages.inventory;
        let installed_count = catalog
            .pins
            .iter()
            .filter(|pin| {
                pin_install_presence(&pin.name, declared, builtins) != InstallPresence::NotInstalled
            })
            .count();
        let input = &self.packages.tack_filter;
        let query = input.read(cx).text().trim().to_ascii_lowercase();
        let mut matches: Vec<_> = catalog
            .pins
            .iter()
            .filter(|pin| {
                let presence = pin_install_presence(&pin.name, declared, builtins);
                let tracked = browser.settings.pins.contains_key(&pin.name);
                let has_update = browser.results.get(&pin.name).is_some_and(|r| r.rev.is_some());
                matches_filter(browser.filter, pin, presence, tracked, has_update, &query)
            })
            .collect();
        matches.sort_by_key(|pin| {
            let tracked = browser.settings.pins.contains_key(&pin.name);
            let has_update = browser.results.get(&pin.name).is_some_and(|r| r.rev.is_some());
            (!tracked, !has_update)
        });
        let (clamped_page, start, end) = clamp_page(browser.page, matches.len(), PAGE);
        let mut rows = vec![
            row(&t)
                .py(px(8.0))
                .min_h(px(48.0))
                .child(div().flex_1().min_w(px(180.)).flex().flex_col().child(input.clone()))
                .child(
                    div()
                        .text_sm()
                        .flex_none()
                        .text_color(t.fg_muted)
                        .child(if end == 0 {
                            "No matches".to_owned()
                        } else {
                            format!("{}–{} of {}", start + 1, end, matches.len())
                        }),
                )
                .child(btn_click(
                    "tack-prev",
                    "Previous",
                    BtnVariant::Flat,
                    start == 0,
                    &t,
                    cx.listener(move |this, _, _, cx| {
                        this.packages.tack.page = clamped_page.saturating_sub(1);
                        cx.notify();
                    }),
                ))
                .child(btn_click(
                    "tack-next",
                    "Next",
                    BtnVariant::Flat,
                    end == matches.len(),
                    &t,
                    cx.listener(move |this, _, _, cx| {
                        this.packages.tack.page = clamped_page + 1;
                        cx.notify();
                    }),
                )),
            row(&t)
                .py(px(6.0))
                .min_h(px(40.0))
                .flex_wrap()
                .justify_between()
                .child(self.tack_filter_bar(
                    catalog.pins.len(),
                    installed_count,
                    tracked_count,
                    updates_count,
                    cx,
                )),
        ];
        if matches.is_empty() {
            rows.push(
                row(&t).child(
                    div()
                        .text_size(px(12.5))
                        .text_color(t.fg_muted)
                        .child(empty_filter_message(browser.filter)),
                ),
            );
        }
        for pin in &matches[start..end] {
            let presence = pin_install_presence(&pin.name, declared, builtins);
            rows.push(self.render_tack_row(pin, presence, enabled, busy, cx));
        }
        section.child(rows_card(&t, rows))
    }
}
