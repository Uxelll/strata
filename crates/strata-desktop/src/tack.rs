use crate::config::AppConfig;
use crate::json::JsonValue;
use crate::schema::{TackRevision, TackSelection, TackSettings};
use crate::state::{mutate_manifest, SaveOutcome, StateError};
use std::collections::{HashMap, HashSet};
use std::env;
use std::process::Command;

#[derive(serde::Deserialize)]
pub struct TackPin {
    pub name: String,
    pub version: String,
    #[serde(flatten)]
    pub revision: TackRevision,
    pub url: String,
}

#[derive(Clone, Debug)]
pub enum TackEdit {
    Toggle,
    Track(String, TackRevision),
    Remove(String),
    Update(String, TackRevision),
    Rollback(String),
}

impl TackEdit {
    pub fn target_pin(&self) -> Option<&str> {
        match self {
            Self::Track(n, _) | Self::Remove(n) | Self::Update(n, _) | Self::Rollback(n) => {
                Some(n.as_str())
            }
            Self::Toggle => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TackPlan {
    pub(crate) expected: TackSettings,
    pub(crate) snapshot: String,
    pub(crate) edit: TackEdit,
}

#[derive(serde::Deserialize)]
pub struct TackCatalog {
    pub snapshot: String,
    pub pins: Vec<TackPin>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TackFilterMode {
    #[default]
    All,
    Installed,
    Tracked,
    Updates,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct TackRelease {
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub current_tag: Option<String>,
    #[serde(default)]
    pub latest_tag: Option<String>,
    pub message: String,
    pub rev: Option<String>,
}

#[derive(serde::Deserialize)]
pub struct TackBatchReply {
    pub results: HashMap<String, TackRelease>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallPresence {
    Declared,
    Builtin,
    NotInstalled,
}

pub fn apply_tack_edit(
    current: &TackSettings,
    edit: &TackEdit,
) -> Result<TackSettings, &'static str> {
    let mut settings = current.clone();
    if !settings.enabled && !matches!(edit, TackEdit::Toggle) {
        return Err("Tack settings changed. Reload pins.");
    }
    match edit {
        TackEdit::Toggle => settings.enabled = !settings.enabled,
        TackEdit::Track(name, rev) => {
            if settings.pins.contains_key(name) {
                return Err("Tack settings changed. Reload pins.");
            }
            settings.pins.insert(
                name.clone(),
                TackSelection {
                    current: rev.clone(),
                    previous: None,
                },
            );
        }
        TackEdit::Remove(name) => {
            settings
                .pins
                .remove(name)
                .ok_or("Tack settings changed. Reload pins.")?;
        }
        TackEdit::Update(name, next) => {
            let pin = settings
                .pins
                .get_mut(name)
                .ok_or("Tack settings changed. Reload pins.")?;
            if pin.current.rev == next.rev {
                return Err("Tack settings changed. Reload pins.");
            }
            pin.previous = Some(std::mem::replace(&mut pin.current, next.clone()));
        }
        TackEdit::Rollback(name) => {
            let pin = settings
                .pins
                .get_mut(name)
                .ok_or("Tack settings changed. Reload pins.")?;
            pin.current = pin
                .previous
                .take()
                .ok_or("Tack settings changed. Reload pins.")?;
        }
    }
    Ok(settings)
}

impl TackPlan {
    pub(crate) fn validate_catalog(&self, catalog: &TackCatalog) -> Result<(), String> {
        if catalog.snapshot != self.snapshot
            || matches!(&self.edit, TackEdit::Track(name, rev)
                if !catalog
                    .pins
                    .iter()
                    .any(|pin| &pin.name == name && &pin.revision == rev))
        {
            Err("Pins changed. Reload and review again.".into())
        } else {
            Ok(())
        }
    }

    pub fn save(
        self,
        cfg: &AppConfig,
    ) -> Result<(SaveOutcome, Option<TackSettings>), StateError> {
        let catalog: TackCatalog =
            read_tack(&cfg.flake_dir.value, &[]).map_err(StateError::InvalidInput)?;
        self.validate_catalog(&catalog)
            .map_err(StateError::InvalidInput)?;
        self.persist(cfg)
    }

    pub(crate) fn persist(
        self,
        cfg: &AppConfig,
    ) -> Result<(SaveOutcome, Option<TackSettings>), StateError> {
        let mut updated = None;
        let outcome = mutate_manifest(
            cfg,
            "Tack settings saved. Review the rebuild to apply.",
            |doc| {
                let settings =
                    TackSettings::from_manifest(doc).map_err(StateError::InvalidInput)?;
                if settings != self.expected {
                    return Err(StateError::InvalidInput(
                        "Tack settings changed. Reload pins.".into(),
                    ));
                }
                let settings = apply_tack_edit(&settings, &self.edit)
                    .map_err(|msg| StateError::InvalidInput(msg.into()))?;
                let json = serde_json::to_string(&settings)
                    .map_err(|e| StateError::InvalidInput(e.to_string()))?;
                doc.set(
                    "tack",
                    JsonValue::parse(&json).map_err(|e| StateError::InvalidInput(e.to_string()))?,
                );
                updated = Some(settings);
                Ok(())
            },
        )?;
        let saved = if outcome.dry_run { None } else { updated };
        Ok((outcome, saved))
    }
}

pub fn read_tack<T: serde::de::DeserializeOwned>(
    flake: &std::path::Path,
    args: &[&str],
) -> Result<T, String> {
    let mut command = Command::new(env!("STRATA_TACK_READER"));
    let directory = std::path::absolute(flake)
        .map_err(|_| "Cannot resolve the flake directory.")?
        .join(".tack");
    command
        .env_clear()
        .current_dir("/")
        .arg(directory)
        .args(args);
    if args.contains(&"--prepare") {
        command.env(
            "HOME",
            env::var_os("HOME").ok_or("Missing home directory.")?,
        );
    }
    let output = command
        .output()
        .map_err(|_| "Cannot start the pin reader.")?;
    if !output.status.success() {
        let prefix = if args.contains(&"--prepare") {
            "Could not verify this release. Check tags again before retrying."
        } else if !args.is_empty() {
            "Check failed. Check your connection or reload the pins."
        } else {
            "Cannot read pins. The flake needs a valid pin pair matching this catalog."
        };
        let detail = String::from_utf8_lossy(&output.stderr)
            .lines()
            .rev()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(|line| {
                line.strip_prefix("Pin operation stopped:")
                    .unwrap_or(line)
                    .trim()
            })
            .filter(|line| !line.is_empty() && line.len() <= 140)
            .map(str::to_string);
        return Err(match detail {
            Some(reason) => format!("{prefix} ({reason})"),
            None => prefix.into(),
        });
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "Invalid pin reader response.".into())
}

pub fn pin_install_presence(
    name: &str,
    declared: &HashSet<String>,
    builtins: &HashMap<String, String>,
) -> InstallPresence {
    let wrapped = name.strip_suffix("-unwrapped");
    if declared.contains(name) || wrapped.is_some_and(|w| declared.contains(w)) {
        InstallPresence::Declared
    } else if builtins.contains_key(name) || wrapped.is_some_and(|w| builtins.contains_key(w)) {
        InstallPresence::Builtin
    } else {
        InstallPresence::NotInstalled
    }
}

pub fn repo_slug(url: &str) -> &str {
    url.strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("https://gitlab.com/"))
        .or_else(|| url.strip_prefix("https://codeberg.org/"))
        .or_else(|| url.strip_prefix("https://"))
        .map(|s| s.trim_end_matches(".git").trim_end_matches('/'))
        .unwrap_or(url)
}

pub fn clamp_page(page: usize, total_items: usize, page_size: usize) -> (usize, usize, usize) {
    if total_items == 0 || page_size == 0 {
        return (0, 0, 0);
    }
    let max_page = (total_items - 1) / page_size;
    let clamped = page.min(max_page);
    let start = clamped * page_size;
    let end = (start + page_size).min(total_items);
    (clamped, start, end)
}

pub fn matches_filter(
    filter: TackFilterMode,
    pin: &TackPin,
    presence: InstallPresence,
    tracked: bool,
    has_update: bool,
    query: &str,
) -> bool {
    let text_ok = query.is_empty()
        || pin.name.contains(query)
        || pin.url.to_ascii_lowercase().contains(query);
    if !text_ok {
        return false;
    }
    match filter {
        TackFilterMode::All => true,
        TackFilterMode::Installed => presence != InstallPresence::NotInstalled,
        TackFilterMode::Tracked => tracked,
        TackFilterMode::Updates => has_update,
    }
}

pub fn display_version(
    pin: &TackPin,
    current: &TackRevision,
    known_tags: &HashMap<(String, String), String>,
) -> String {
    if current == &pin.revision {
        pin.version.clone()
    } else if let Some(tag) = known_tags.get(&(pin.name.clone(), current.rev.clone())) {
        tag.clone()
    } else {
        format!("custom-{}", &current.rev[..7.min(current.rev.len())])
    }
}

pub fn batch_check_summary(total: usize, updates: usize, failed: usize) -> (bool, String) {
    let noun = if total == 1 { "" } else { "s" };
    let msg = if updates > 0 {
        let up_noun = if updates == 1 { "" } else { "s" };
        format!("Checked {total} tracked pin{noun} · {updates} update{up_noun} available.")
    } else if failed > 0 {
        format!("Checked {total} tracked pin{noun} · {failed} failed.")
    } else {
        format!("Checked {total} tracked pin{noun} · All up to date.")
    };
    (failed == 0 || updates > 0, msg)
}

pub fn tack_section_title(enabled: bool, tracked: usize, updates: usize) -> String {
    let mode = if enabled { "On" } else { "Off" };
    if updates > 0 {
        format!(
            "Tack pins · {mode} · {tracked} tracked · {updates} update{}",
            if updates == 1 { "" } else { "s" }
        )
    } else {
        format!("Tack pins · {mode} · {tracked} tracked")
    }
}

pub fn empty_filter_message(filter: TackFilterMode) -> &'static str {
    match filter {
        TackFilterMode::Updates => {
            "No updates found yet. Click Check tags or Check tracked to query upstream releases."
        }
        TackFilterMode::Tracked => {
            "No tracked pins match. Turn Tack on and click Track on any package."
        }
        TackFilterMode::Installed => {
            "No installed packages match this search in the Tack catalog."
        }
        TackFilterMode::All => "No pins match this search.",
    }
}

pub fn confirm_edit_detail(
    plan: &TackPlan,
    catalog: &TackCatalog,
    declared: &HashSet<String>,
    builtins: &HashMap<String, String>,
) -> Option<(String, String)> {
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
        _ => return None,
    };
    let pin = plan.expected.pins.get(name)?;
    let source = catalog.pins.iter().find(|p| p.name == *name)?;
    let install_note = match pin_install_presence(name, declared, builtins) {
        InstallPresence::Declared => "App status: Installed (declared in extraPackages)",
        InstallPresence::Builtin => "App status: Installed (built-in system tool)",
        InstallPresence::NotInstalled => {
            "App status: Not installed (tracking overrides version once installed)"
        }
    };
    let target = match next {
        Some(rev) => format!("Proposed: {}\n{}", rev.rev, rev.nar_hash),
        None => "Restore nixpkgs and remove this pin’s rollback history.".into(),
    };
    let detail = format!(
        "{}\n{}\nSaved: {}\n{target}",
        source.url, install_note, pin.current.rev
    );
    Some((format!("{title} {name}?"), detail))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pin(name: &str, url: &str) -> TackPin {
        TackPin {
            name: name.into(),
            version: "1.0.0".into(),
            revision: TackRevision {
                rev: "a".repeat(40),
                nar_hash: format!("sha256-{}=", "A".repeat(43)),
            },
            url: url.into(),
        }
    }

    #[test]
    fn clamps_page_when_filter_shrinks_results() {
        assert_eq!(clamp_page(4, 2, 5), (0, 0, 2));
        assert_eq!(clamp_page(3, 12, 5), (2, 10, 12));
        assert_eq!(clamp_page(1, 0, 5), (0, 0, 0));
        assert_eq!(clamp_page(0, 5, 5), (0, 0, 5));
    }

    #[test]
    fn resolves_installed_presence_and_unwrapped_aliases() {
        let mut declared = HashSet::new();
        declared.insert("ripgrep".to_string());
        let mut builtins = HashMap::new();
        builtins.insert("fastfetch".to_string(), "Core".to_string());
        builtins.insert("fd".to_string(), "Core".to_string());

        assert_eq!(
            pin_install_presence("ripgrep", &declared, &builtins),
            InstallPresence::Declared
        );
        assert_eq!(
            pin_install_presence("fastfetch-unwrapped", &declared, &builtins),
            InstallPresence::Builtin
        );
        assert_eq!(
            pin_install_presence("fd", &declared, &builtins),
            InstallPresence::Builtin
        );
        assert_eq!(
            pin_install_presence("bcal", &declared, &builtins),
            InstallPresence::NotInstalled
        );
    }

    #[test]
    fn filters_by_mode_and_formats_repo_slugs() {
        let pin = sample_pin("ripgrep", "https://github.com/BurntSushi/ripgrep.git");
        assert_eq!(repo_slug(&pin.url), "BurntSushi/ripgrep");
        assert_eq!(
            repo_slug("https://codeberg.org/dnkl/fuzzel"),
            "dnkl/fuzzel"
        );
        assert!(matches_filter(
            TackFilterMode::Installed,
            &pin,
            InstallPresence::Declared,
            false,
            false,
            "burntsushi"
        ));
        assert!(!matches_filter(
            TackFilterMode::Installed,
            &pin,
            InstallPresence::NotInstalled,
            true,
            false,
            ""
        ));
        assert!(matches_filter(
            TackFilterMode::Tracked,
            &pin,
            InstallPresence::NotInstalled,
            true,
            false,
            ""
        ));
        assert!(!matches_filter(
            TackFilterMode::Updates,
            &pin,
            InstallPresence::Declared,
            true,
            false,
            ""
        ));
        assert!(matches_filter(
            TackFilterMode::Updates,
            &pin,
            InstallPresence::Declared,
            true,
            true,
            ""
        ));
    }

    #[test]
    fn formats_version_summary_and_section_title() {
        let pin = sample_pin("btop", "https://github.com/aristocratos/btop");
        let custom = TackRevision {
            rev: "1234567".to_string() + &"0".repeat(33),
            nar_hash: format!("sha256-{}=", "A".repeat(43)),
        };
        let mut known = HashMap::new();
        assert_eq!(display_version(&pin, &pin.revision, &known), "1.0.0");
        assert_eq!(display_version(&pin, &custom, &known), "custom-1234567");
        known.insert(("btop".into(), custom.rev.clone()), "v1.4.9".into());
        assert_eq!(display_version(&pin, &custom, &known), "v1.4.9");
        assert_eq!(
            batch_check_summary(2, 1, 0),
            (true, "Checked 2 tracked pins · 1 update available.".into())
        );
        assert_eq!(
            batch_check_summary(1, 0, 1),
            (false, "Checked 1 tracked pin · 1 failed.".into())
        );
        assert_eq!(
            batch_check_summary(3, 0, 0),
            (true, "Checked 3 tracked pins · All up to date.".into())
        );
        assert_eq!(
            tack_section_title(true, 2, 1),
            "Tack pins · On · 2 tracked · 1 update"
        );
        assert_eq!(
            tack_section_title(false, 0, 0),
            "Tack pins · Off · 0 tracked"
        );
    }

    #[test]
    fn exhaustive_tack_state_machine_invariants() {
        use std::collections::{BTreeSet, VecDeque};

        let rev = |c: &str| TackRevision {
            rev: c.repeat(40),
            nar_hash: format!("sha256-{}=", "A".repeat(43)),
        };
        let names = ["btop", "fd"];
        let revs = [rev("a"), rev("b"), rev("c")];
        let mut actions = vec![TackEdit::Toggle];
        for name in names {
            actions.push(TackEdit::Remove(name.into()));
            actions.push(TackEdit::Rollback(name.into()));
            for r in &revs {
                actions.push(TackEdit::Track(name.into(), r.clone()));
                actions.push(TackEdit::Update(name.into(), r.clone()));
            }
        }

        let initial = TackSettings::default();
        let key = |s: &TackSettings| serde_json::to_string(s).unwrap();
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        visited.insert(key(&initial));
        queue.push_back(initial);
        let mut transitions = 0usize;

        while let Some(state) = queue.pop_front() {
            let encoded = key(&state);
            let mut doc = JsonValue::parse("{}").unwrap();
            doc.set("tack", JsonValue::parse(&encoded).unwrap());
            assert_eq!(TackSettings::from_manifest(&doc).unwrap(), state);

            for pin in state.pins.values() {
                assert_ne!(pin.previous.as_ref(), Some(&pin.current));
            }

            for action in &actions {
                transitions += 1;
                let outcome = apply_tack_edit(&state, action);
                if !state.enabled && !matches!(action, TackEdit::Toggle) {
                    assert!(outcome.is_err());
                    continue;
                }
                let Ok(next) = outcome else {
                    continue;
                };
                match action {
                    TackEdit::Toggle => {
                        assert_eq!(next.enabled, !state.enabled);
                        assert_eq!(next.pins, state.pins);
                    }
                    TackEdit::Track(target, r) => {
                        assert_eq!(next.pins[target].current, *r);
                        assert!(next.pins[target].previous.is_none());
                        for other in names.iter().filter(|n| **n != *target) {
                            assert_eq!(next.pins.get(*other), state.pins.get(*other));
                        }
                        let removed =
                            apply_tack_edit(&next, &TackEdit::Remove(target.clone())).unwrap();
                        assert_eq!(removed.pins, state.pins);
                    }
                    TackEdit::Update(target, r) => {
                        assert_eq!(next.pins[target].current, *r);
                        assert_eq!(
                            next.pins[target].previous.as_ref(),
                            Some(&state.pins[target].current)
                        );
                        for other in names.iter().filter(|n| **n != *target) {
                            assert_eq!(next.pins.get(*other), state.pins.get(*other));
                        }
                        let rolled =
                            apply_tack_edit(&next, &TackEdit::Rollback(target.clone())).unwrap();
                        assert_eq!(rolled.pins[target].current, state.pins[target].current);
                        assert!(rolled.pins[target].previous.is_none());
                        assert!(
                            apply_tack_edit(&rolled, &TackEdit::Rollback(target.clone())).is_err()
                        );
                    }
                    TackEdit::Rollback(target) => {
                        assert!(next.pins[target].previous.is_none());
                        assert!(
                            apply_tack_edit(&next, &TackEdit::Rollback(target.clone())).is_err()
                        );
                        for other in names.iter().filter(|n| **n != *target) {
                            assert_eq!(next.pins.get(*other), state.pins.get(*other));
                        }
                    }
                    TackEdit::Remove(target) => {
                        assert!(!next.pins.contains_key(target));
                        for other in names.iter().filter(|n| **n != *target) {
                            assert_eq!(next.pins.get(*other), state.pins.get(*other));
                        }
                    }
                }
                let next_key = key(&next);
                if visited.insert(next_key) {
                    queue.push_back(next);
                }
            }
        }
        assert_eq!(visited.len(), 200);
        assert_eq!(transitions, 200 * actions.len());
    }
}
