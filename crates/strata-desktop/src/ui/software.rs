//! Storefront details and installation. Nix remains authoritative for package availability.
use super::design_system::{
    btn, btn_click, card, icon, row_text, rows_card, section_title, status_text, BadgeTone,
    BtnVariant,
};
use super::StrataApp;
use crate::config::AppConfig;
use crate::packages::{
    verify_declared_packages, PackageSearchHit, PackageSyncState, PackageVerifyInfo, VerifyStatus,
};
use crate::state::{add_packages_after_preview, SaveOutcome, StateError};
use gpui::{
    div, img, prelude::*, px, AnyElement, Context, Image, ImageFormat, ObjectFit, StyledImage,
};
use std::sync::{Arc, LazyLock};

pub(super) struct Featured {
    pub name: &'static str,
    pub attr: &'static str,
    pub category: &'static str,
    description: &'static str,
    pub icon: Arc<Image>,
    screenshots: [Arc<Image>; 2],
}

macro_rules! app {
    ($file:literal, $name:literal, $attr:literal, $category:literal, $description:literal) => {{
        let png = |data: &[u8]| Arc::new(Image::from_bytes(ImageFormat::Png, data.to_vec()));
        Featured {
            name: $name,
            attr: $attr,
            category: $category,
            description: $description,
            icon: png(include_bytes!(concat!(
                "../../assets/software/",
                $file,
                ".png"
            ))),
            screenshots: [
                png(include_bytes!(concat!(
                    "../../assets/software/",
                    $file,
                    "0.png"
                ))),
                png(include_bytes!(concat!(
                    "../../assets/software/",
                    $file,
                    "1.png"
                ))),
            ],
        }
    }};
}

pub(super) static FEATURED: LazyLock<Featured> = LazyLock::new(|| {
    app!("audacity", "Audacity", "audacity", "Audio editing",
    "Record vocals and instruments on separate tracks, remove background noise and mix a finished podcast or song. Switch to the spectrogram to see which frequencies a sound occupies.")
});
pub(super) static PICKS: LazyLock<[Featured; 6]> = LazyLock::new(|| {
    [
    app!("krita", "Krita", "krita", "Digital painting", "Sketch with pressure-sensitive brushes, build up color on separate layers and paint textures with custom brush presets. Use the timeline to turn your drawings into frame-by-frame animation."),
    app!("blender", "Blender", "blender", "3D & animation", "Model and sculpt objects, give them materials and light the scene. Animate characters with a rig, then render the finished sequence or composite it with live footage."),
    app!("vlc", "VLC", "vlc", "Video & music", "Play local videos, music and network streams. Switch audio tracks, adjust subtitle timing or build a playlist from a folder of media."),
    app!("joplin", "Joplin", "joplin-desktop", "Notes & tasks", "Organize notes and to-do lists in notebooks. Write in Markdown, attach files and search your collection offline. Optional sync keeps your notes available across devices."),
    app!("inkscape", "Inkscape", "inkscape", "Vector graphics", "Draw logos, diagrams and illustrations with editable paths, shapes and text. Save your work as SVG for sharp graphics at any scale or export a PNG for sharing."),
    app!("kdenlive", "Kdenlive", "kdePackages.kdenlive", "Video editing", "Arrange video clips, music and narration on a multitrack timeline. Add titles and transitions, fine-tune colors and edit high-resolution footage using lightweight proxy clips."),
]
});

#[derive(Clone)]
pub(super) struct StoreApp {
    pub hit: PackageSearchHit,
    pub name: String,
    pub summary: String,
    description: String,
    icon: Option<Arc<Image>>,
    screenshots: Vec<Arc<Image>>,
    links: Vec<String>,
    loading: bool,
}

impl StoreApp {
    pub fn from_hit(hit: PackageSearchHit) -> Self {
        let data = crate::appstream::lookup(&hit.attr).unwrap_or_default();
        let pick = std::iter::once(&*FEATURED)
            .chain(PICKS.iter())
            .find(|app| app.attr == hit.attr);
        let name = if data.name.is_empty() {
            hit.attr.clone()
        } else {
            data.name
        };
        let summary = if data.summary.is_empty() {
            hit.description.clone()
        } else {
            data.summary
        };
        let description = if data.description.is_empty() {
            summary.clone()
        } else {
            data.description
        };
        let icon = data
            .icon_png
            .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
            .or_else(|| pick.map(|app| app.icon.clone()));
        Self {
            hit,
            name,
            summary,
            description,
            icon,
            screenshots: pick.map(|app| app.screenshots.to_vec()).unwrap_or_default(),
            links: data.screenshots,
            loading: false,
        }
    }

    pub fn icon(&self, size: f32, t: &crate::theme::DesignTokens) -> AnyElement {
        if let Some(icon) = &self.icon {
            img(icon.clone()).size(px(size)).into_any_element()
        } else {
            div()
                .size(px(size))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(size * 0.24))
                .bg(t.accent_soft)
                .child(icon("package", size * 0.46, t.accent))
                .into_any_element()
        }
    }
}

impl Featured {
    pub fn details(&self) -> StoreApp {
        StoreApp {
            hit: PackageSearchHit {
                attr: self.attr.into(),
                version: String::new(),
                description: self.description.into(),
                broken: false,
                unfree: false,
            },
            name: self.name.into(),
            summary: self.category.into(),
            description: self.description.into(),
            icon: Some(self.icon.clone()),
            screenshots: self.screenshots.to_vec(),
            links: Vec::new(),
            loading: false,
        }
    }
}

pub(super) fn apply_packages(
    cfg: &AppConfig,
    items: &[String],
    store: bool,
    expected: &crate::json::JsonValue,
) -> Result<SaveOutcome, StateError> {
    if crate::state::load_manifest(&cfg.manifest_path.value).map_err(StateError::Io)? != *expected {
        return Err(StateError::InvalidInput(
            "Configuration changed. Preview again.".into(),
        ));
    }
    let inventory = crate::packages::profile_inventory(cfg, expected);
    for name in items {
        if let Some(reason) = inventory.get(name.trim()) {
            return Err(StateError::InvalidInput(format!(
                "{name} supplied by {reason}"
            )));
        }
    }
    let out = if store && items.len() == 1 && !cfg.dry_run.value {
        let info = verify_declared_packages(cfg, items).map_err(StateError::InvalidInput)?;
        save_verified(cfg, &items[0], &info, Some(expected))?
    } else {
        add_packages_after_preview(cfg, items, Some(expected))?
    };
    if !out.dry_run {
        let saved = crate::state::list_packages(
            &crate::state::load_manifest(&cfg.manifest_path.value).map_err(StateError::Io)?,
        );
        if !items.iter().all(|i| saved.contains(i)) {
            return Err(StateError::Io(
                "Saved packages differ from preview. Reload configuration.".into(),
            ));
        }
    }
    Ok(out)
}

fn save_verified(
    cfg: &AppConfig,
    attr: &str,
    results: &[PackageVerifyInfo],
    expected: Option<&crate::json::JsonValue>,
) -> Result<SaveOutcome, StateError> {
    match results {
        [info] if info.attr == attr && info.status == VerifyStatus::Verified && !info.unfree => {
            add_packages_after_preview(cfg, &[attr.to_owned()], expected)
        }
        _ => Err(StateError::InvalidInput(format!(
            "Cannot install {attr}. Check availability and license in the pinned catalog."
        ))),
    }
}

impl StrataApp {
    pub(super) fn open_store_app(&mut self, mut app: StoreApp, cx: &mut Context<Self>) {
        self.packages.detail_seq = self.packages.detail_seq.wrapping_add(1);
        let seq = self.packages.detail_seq;
        if app.screenshots.is_empty() && !app.links.is_empty() {
            app.loading = true;
            let links = std::mem::take(&mut app.links);
            self.run_bg(
                move || {
                    links
                        .iter()
                        .filter_map(|url| crate::appstream::download_png(url))
                        .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
                        .collect::<Vec<_>>()
                },
                move |this, images, cx| {
                    if this.packages.detail_seq == seq {
                        if let Some(detail) = &mut this.packages.detail {
                            detail.screenshots = images;
                            detail.loading = false;
                            cx.notify();
                        }
                    }
                },
                cx,
            );
        }
        self.packages.detail = Some(app);
        cx.notify();
    }

    pub(super) fn preview_packages(
        &mut self,
        items: Vec<String>,
        store: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some((pkg, reason)) = items
            .iter()
            .find_map(|p| self.packages.inventory.get(p).map(|r| (p, r)))
        {
            self.set_status(false, format!("{pkg} already supplied by {reason}"), cx);
            return;
        }
        let doc = self.cached_doc().into_owned();
        self.review_software(
            format!("Save {} to manifest.json",items.join(", ")),
            "Nix packages become active after Review & Apply. This step only saves the declaration.",
            "Save",
            super::state::ConfirmAction::SavePackages(items,store,Box::new(doc)),
            cx,
        )
    }

    pub(super) fn review_software(
        &mut self,
        message: String,
        detail: &str,
        label: &str,
        action: super::state::ConfirmAction,
        cx: &mut Context<Self>,
    ) {
        self.open_confirm(
            "Review software change",
            message,
            Some(detail.into()),
            if self.cfg.dry_run.value {
                "Simulate"
            } else {
                label
            },
            false,
            action,
            cx,
        )
    }

    pub(super) fn store_details(
        &self,
        app: &StoreApp,
        builtin: bool,
        declared: Option<PackageSyncState>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let attr = app.hit.attr.clone();
        let restricted = app.hit.broken || app.hit.unfree;
        let label = match (builtin, declared) {
            (true, _) => "Built in",
            (_, Some(PackageSyncState::Active)) => "Installed",
            (_, Some(PackageSyncState::PendingAdd)) => "Pending rebuild",
            (_, Some(PackageSyncState::DeclaredOnly)) => "In configuration",
            _ if app.hit.broken => "Broken",
            _ if app.hit.unfree => "Unfree",
            _ if self.packages.installing.as_ref() == Some(&attr) => "Checking…",
            _ => "Install",
        };
        let action = if !builtin
            && matches!(
                declared,
                Some(PackageSyncState::PendingAdd | PackageSyncState::DeclaredOnly)
            ) {
            btn(
                "store-rebuild",
                "Review updates",
                BtnVariant::Suggested,
                false,
                &t,
            )
            .on_click(cx.listener(|this, _, _, cx| this.switch_to_page("lifecycle", cx)))
        } else {
            btn_click(
                "store-install",
                label,
                BtnVariant::Suggested,
                builtin || restricted || declared.is_some() || self.packages.installing.is_some(),
                &t,
                cx.listener(move |this, _, _, cx| {
                    this.preview_packages(vec![attr.clone()], true, cx)
                }),
            )
        };
        let mut subtitle = app.hit.attr.clone();
        if !app.hit.version.is_empty() {
            subtitle.push_str(&format!(" · v{}", app.hit.version));
        }
        let hint = if let Some(reason) = self.packages.inventory.get(&app.hit.attr) {
            Some(format!("Included by {reason}"))
        } else if declared == Some(PackageSyncState::Active) {
            None
        } else if declared.is_some() {
            Some(format!(
                "{} is saved in your configuration. Rebuild and switch to apply it.",
                app.name
            ))
        } else if restricted {
            Some("This package is marked broken or unfree in the pinned catalog.".to_owned())
        } else {
            Some("Installing saves this app to your configuration. Rebuild and switch to start using it.".to_owned())
        };

        let back = btn("store-back", "Back to apps", BtnVariant::Flat, false, &t).on_click(
            cx.listener(|this, _, _, cx| {
                this.packages.detail = None;
                cx.notify();
            }),
        );

        let header = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_start()
            .gap(px(18.0))
            .child(app.icon(76.0, &t))
            .child(
                div()
                    .flex_1()
                    .min_w(px(240.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(24.0))
                            .line_height(px(29.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(t.fg)
                            .child(app.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.fg_muted)
                            .child(subtitle),
                    )
                    .when(!app.description.is_empty(), |d| {
                        d.child(
                            div()
                                .mt(px(5.0))
                                .max_w(px(560.0))
                                .text_size(px(13.0))
                                .line_height(px(19.0))
                                .text_color(t.fg_secondary)
                                .child(app.description.clone()),
                        )
                    })
                    .child(
                        div()
                            .mt(px(9.0))
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(action)
                            .when(builtin || declared == Some(PackageSyncState::Active), |d| {
                                d.child(status_text(
                                    "check-circle",
                                    if builtin { "Built in" } else { "Declared" },
                                    BadgeTone::Ok,
                                    &t,
                                ))
                            }),
                    ),
            );

        let mut body = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(back)
            .child(header)
            .when_some(hint, |d, text| {
                d.child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .px(px(13.0))
                        .py(px(10.0))
                        .rounded(px(10.0))
                        .bg(t.accent_softer)
                        .border_1()
                        .border_color(t.accent_border)
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(t.fg_secondary)
                        .child(text),
                )
            });

        if !app.screenshots.is_empty() {
            body = body.child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(section_title("Screenshots", None, None, &t))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(12.0))
                            .children(app.screenshots.iter().map(|shot| {
                                div()
                                    .flex_1()
                                    .min_w(px(260.0))
                                    .rounded(px(12.0))
                                    .overflow_hidden()
                                    .bg(t.card_bg)
                                    .border_1()
                                    .border_color(t.border)
                                    .child(
                                        img(shot.clone())
                                            .w_full()
                                            .h(px(220.0))
                                            .object_fit(ObjectFit::Contain),
                                    )
                            })),
                    ),
            );
        } else if app.loading {
            body = body.child(card(&t).child(row_text(
                "Loading screenshots…",
                "Images are fetched from the application catalog.",
                &t,
            )));
        }

        let info_rows = vec![
            div()
                .w_full()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .px(px(14.0))
                .py(px(11.0))
                .child(icon("store", 16.0, t.fg_muted))
                .child(row_text(
                    "Package",
                    "Nixpkgs attribute used by your configuration",
                    &t,
                ))
                .child(
                    div()
                        .font_family("JetBrains Mono")
                        .text_size(px(11.0))
                        .text_color(t.fg_secondary)
                        .child(app.hit.attr.clone()),
                ),
            div()
                .w_full()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .px(px(14.0))
                .py(px(11.0))
                .child(icon("info", 16.0, t.fg_muted))
                .child(row_text("Version", "Resolved from the pinned catalog", &t))
                .child(div().text_size(px(12.0)).text_color(t.fg_secondary).child(
                    if app.hit.version.is_empty() {
                        "Not resolved yet".to_string()
                    } else {
                        format!("v{}", app.hit.version)
                    },
                )),
            div()
                .w_full()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .px(px(14.0))
                .py(px(11.0))
                .child(icon("shield", 16.0, t.fg_muted))
                .child(row_text(
                    "Configuration",
                    "Install verifies the exact package before saving",
                    &t,
                ))
                .child(status_text(
                    if restricted { "alert" } else { "check-circle" },
                    label,
                    if restricted {
                        BadgeTone::Warn
                    } else if declared.is_some() || builtin {
                        BadgeTone::Ok
                    } else {
                        BadgeTone::Muted
                    },
                    &t,
                )),
        ];
        body = body.child(
            div()
                .w_full()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(section_title("About this app", None, None, &t))
                .child(rows_card(&t, info_rows)),
        );

        body.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConfigOverrides;
    use crate::state::{initialize_manifest_from_template, list_packages, load_manifest};
    use std::fs;
    #[test]
    fn catalog_details_preserve_nix_identity_and_flags() {
        let hit = PackageSearchHit {
            attr: "gimp".into(),
            version: "3.0".into(),
            description: "Nix summary".into(),
            broken: true,
            unfree: false,
        };
        let app = StoreApp::from_hit(hit.clone());
        assert_eq!(app.hit, hit);
        assert!(app.icon.is_some());
        assert!(!app.links.is_empty());
        assert_ne!(app.description, hit.description);
        let fallback = StoreApp::from_hit(PackageSearchHit {
            attr: "python3Packages.gimp".into(),
            ..hit
        });
        assert_eq!(fallback.name, "python3Packages.gimp");
        assert_eq!(fallback.description, "Nix summary");
        assert!(fallback.links.is_empty());
        assert!(fallback.icon.is_none());
    }

    #[test]
    fn install_requires_exact_verified_result_and_persists_once() {
        let dir = std::env::temp_dir().join(format!("strata-store-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("manifest.json");
        let cfg = AppConfig::resolve_with_env(
            &ConfigOverrides {
                flake_dir: Some(dir.clone()),
                manifest_path: Some(path.clone()),
                persist_root: Some(dir.join("persist")),
                lock_file: Some(dir.join("strata.lock")),
                ..Default::default()
            },
            &Default::default(),
        )
        .unwrap();
        initialize_manifest_from_template(&cfg).unwrap();
        let before = fs::read(&path).unwrap();
        let stale = load_manifest(&path).unwrap();
        let attr = FEATURED.attr;
        let mut info = PackageVerifyInfo {
            attr: attr.into(),
            status: VerifyStatus::Broken,
            unfree: false,
            version: String::new(),
            description: String::new(),
        };
        assert!(save_verified(&cfg, attr, &[], None).is_err());
        assert!(save_verified(&cfg, attr, std::slice::from_ref(&info), None).is_err());
        info.status = VerifyStatus::Verified;
        assert!(save_verified(&cfg, "krita", std::slice::from_ref(&info), None).is_err());
        info.unfree = true;
        assert!(save_verified(&cfg, attr, std::slice::from_ref(&info), None).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        info.unfree = false;
        for _ in 0..2 {
            save_verified(&cfg, attr, std::slice::from_ref(&info), None).unwrap();
            let saved = list_packages(&load_manifest(&path).unwrap());
            assert_eq!(saved.iter().filter(|pkg| *pkg == attr).count(), 1);
        }
        let saved = fs::read(&path).unwrap();
        assert!(add_packages_after_preview(&cfg, &["hello".into()], Some(&stale)).is_err());
        assert_eq!(fs::read(&path).unwrap(), saved);
        fs::remove_dir_all(dir).unwrap();
    }
}
