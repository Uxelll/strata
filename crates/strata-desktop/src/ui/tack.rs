use super::design_system::{btn_click, row, rows_card, section_title, switch, BtnVariant};
use super::state::ConfirmAction;
use super::StrataApp;
use crate::packages::{read_tack, TackCatalog, TackEdit, TackPlan};
use crate::schema::{TackRevision, TackSettings};
use gpui::{div, prelude::*, px, Context, Div};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Browser {
    pub page: usize,
    generation: u64,
    catalog: Option<Result<TackCatalog, String>>,
    checking: Option<String>,
    settings: TackSettings,
    saving: bool,
    results: HashMap<String, Release>,
}

#[derive(serde::Deserialize)]
struct Release {
    message: String,
    rev: Option<String>,
}

enum Lookup {
    Tags(Release),
    Fetched(TackRevision),
}

impl StrataApp {
    pub(super) fn load_tack(&mut self, cx: &mut Context<Self>) {
        let generation = self.packages.tack.generation.wrapping_add(1);
        self.packages.tack = Browser {
            generation,
            ..Default::default()
        };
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
        let cfg = self.cfg.clone();
        cx.notify();
        self.run_bg(
            move || plan.save(&cfg),
            move |this, result, cx| {
                this.packages.tack.saving = false;
                match result {
                    Ok((out, updated)) => {
                        if !out.dry_run {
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
                    Err(e) => {
                        this.set_status(false, e.to_string(), cx);
                    }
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
        if browser.saving || browser.checking.is_some() || self.worker_busy {
            return;
        }
        let plan = TackPlan {
            expected: browser.settings.clone(),
            snapshot: catalog.snapshot.clone(),
            edit,
        };
        let (name, title, next) = match &plan.edit {
            TackEdit::Update(name, next) => (name, "Update", Some(next)),
            TackEdit::Rollback(name) => (
                name,
                "Roll back",
                plan.expected
                    .pins
                    .get(name)
                    .and_then(|p| p.previous.as_ref()),
            ),
            TackEdit::Remove(name) => (name, "Stop tracking", None),
            _ => return self.save_tack(plan, false, cx),
        };
        let Some(pin) = plan.expected.pins.get(name) else {
            return;
        };
        let Some(source) = catalog.pins.iter().find(|p| p.name == *name) else {
            return;
        };
        let target = match next {
            Some(rev) => format!("Proposed: {}\n{}", rev.rev, rev.nar_hash),
            None => "Restore nixpkgs and remove this pin’s rollback history.".into(),
        };
        let detail = format!("{}\nSaved: {}\n{target}", source.url, pin.current.rev);
        self.open_confirm(
            format!("{title} {name}?"),
            "This changes the saved source. Review the system rebuild before activation. A different source may require compilation.",
            Some(detail),
            if self.cfg.dry_run.value { "Simulate" } else { "Save and review" },
            false,
            ConfirmAction::Tack(Box::new(plan)),
            cx,
        );
    }

    fn check_tack(&mut self, name: String, prepare: Option<String>, cx: &mut Context<Self>) {
        let browser = &mut self.packages.tack;
        let Some(Ok(catalog)) = &browser.catalog else {
            return;
        };
        if browser.checking.is_some() || browser.saving {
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
                let browser = &mut this.packages.tack;
                if browser.generation == generation {
                    browser.checking = None;
                    match result {
                        Ok(Lookup::Tags(release)) => {
                            browser.results.insert(name, release);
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
                            browser.results.insert(name, Release { message, rev: None });
                        }
                    }
                    cx.notify();
                }
            },
            cx,
        );
    }

    pub(super) fn tack_browser(&self, cx: &mut Context<Self>) -> Div {
        const PAGE: usize = 5;
        let t = self.tokens;
        let browser = &self.packages.tack;
        let reload = btn_click(
            "tack-reload",
            "Reload pins",
            BtnVariant::Flat,
            browser.catalog.is_none() || browser.saving,
            &t,
            cx.listener(|this, _, _, cx| this.load_tack(cx)),
        );
        let enabled = browser.settings.enabled;
        let busy = browser.checking.is_some() || browser.saving || self.worker_busy;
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
                        cx.listener(|this, _, _, cx| {
                            this.edit_tack(TackEdit::Toggle, cx);
                        }),
                    )
                    .when(busy, |d| d.opacity(0.48).cursor_default()),
                )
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
        let section = div().w_full().flex().flex_col().child(section_title(
            format!(
                "Tack pins · {} · {} tracked",
                if enabled { "On" } else { "Off" },
                browser.settings.pins.len()
            ),
            Some("Tracking changes sources after a rebuild. It does not install apps."),
            Some(controls.into_any_element()),
            &t,
        ));
        let catalog = match &browser.catalog {
            None => return section.child(row(&t).child("Loading pins…")),
            Some(Err(message)) => return section.child(row(&t).child(message.clone())),
            Some(Ok(catalog)) => catalog,
        };
        let input = &self.packages.tack_filter;
        let query = input.read(cx).text().trim().to_ascii_lowercase();
        let mut matches: Vec<_> = catalog
            .pins
            .iter()
            .filter(|pin| {
                pin.name.contains(&query) || pin.url.to_ascii_lowercase().contains(&query)
            })
            .collect();
        matches.sort_by_key(|pin| !browser.settings.pins.contains_key(&pin.name));
        let start = (browser.page * PAGE).min(matches.len());
        let end = (start + PAGE).min(matches.len());
        let mut rows = vec![row(&t)
            .py(px(8.0))
            .min_h(px(48.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(180.))
                    .flex()
                    .flex_col()
                    .child(input.clone()),
            )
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
                cx.listener(|this, _, _, cx| {
                    this.packages.tack.page -= 1;
                    cx.notify();
                }),
            ))
            .child(btn_click(
                "tack-next",
                "Next",
                BtnVariant::Flat,
                end == matches.len(),
                &t,
                cx.listener(|this, _, _, cx| {
                    this.packages.tack.page += 1;
                    cx.notify();
                }),
            ))];
        for pin in &matches[start..end] {
            let name = pin.name.clone();
            let selected = browser.settings.pins.get(&name);
            let current = selected.map_or(&pin.revision, |p| &p.current);
            let version = if current == &pin.revision {
                pin.version.as_str()
            } else {
                "Selected revision"
            };
            let checking = browser.checking.as_ref() == Some(&name);
            let details = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(13.5))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.fg)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(format!("{} · {} · {:.10}", name, version, current.rev)),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(11.5))
                        .line_height(px(16.0))
                        .text_color(t.fg_muted)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(pin.url.clone()),
                )
                .when_some(browser.results.get(&name), |d, result| {
                    d.child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(px(12.))
                            .line_height(px(16.0))
                            .text_color(t.fg)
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
                    if checking {
                        "Checking…"
                    } else {
                        "Check tags"
                    },
                    BtnVariant::Regular,
                    busy,
                    &t,
                    cx.listener(move |this, _, _, cx| this.check_tack(target.clone(), None, cx)),
                ));
            if enabled {
                if let Some(selected) = selected {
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
                    if selected.previous.is_some() {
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
            rows.push(item);
        }
        section.child(rows_card(&t, rows))
    }
}
