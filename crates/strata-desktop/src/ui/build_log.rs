use gpui::{px, ListAlignment, ListState};

pub(super) struct BuildLog {
    pub lines: Vec<String>,
    pub list: ListState,
    pub visible: bool,
    pub recording: bool,
    pub failure: Option<String>,
    pub copied: bool,
}

impl Default for BuildLog {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            list: ListState::new(0, ListAlignment::Bottom, px(120.0)),
            visible: false,
            recording: false,
            failure: None,
            copied: false,
        }
    }
}

impl BuildLog {
    pub fn progress(&mut self, phase: &str, line: Option<&str>) {
        if !self.recording {
            if !matches!(phase, "Nix Build" | "nixos-rebuild") {
                return;
            }
            *self = Self {
                recording: true,
                visible: self.visible,
                ..Self::default()
            };
        }
        if let Some(line) = line {
            let start = self.lines.len();
            self.lines.extend(line.split('\n').map(str::to_owned));
            self.list.splice(start..start, self.lines.len() - start);
            self.copied = false;
        }
    }

    pub fn finish(&mut self, ok: bool, summary: String) -> String {
        if !self.recording {
            return summary;
        }
        self.recording = false;
        if ok {
            return summary;
        }
        let status = summary.lines().next().unwrap_or("Build failed");
        let reason = cause(&self.lines).unwrap_or(status);
        let mut message: String = reason.chars().take(280).collect();
        if message.len() < reason.len() {
            message.push('…');
        }
        if reason != status {
            message.push('\n');
            message.push_str(status);
        }
        self.failure = Some(message.clone());
        message
    }
}

fn cause(lines: &[String]) -> Option<&str> {
    let mut fallback = None;
    for (i, line) in lines.iter().enumerate().rev() {
        let line = line.trim();
        let Some(reason) = line.strip_prefix("error:") else {
            if !line.is_empty() && !line.starts_with("copying ") && !line.starts_with("::") {
                fallback.get_or_insert(line);
            }
            continue;
        };
        let reason = reason.trim();
        if reason.is_empty() || reason == "Failed assertions:" {
            if let Some(next) = lines[i + 1..]
                .iter()
                .map(|s| s.trim())
                .find(|s| !s.is_empty())
            {
                if !next.starts_with(['…', '.']) && !next.starts_with("at ") {
                    return Some(next);
                }
            }
        } else if reason.contains("dependencies of derivation")
            || reason.starts_with("Cannot build ")
        {
            fallback.get_or_insert(reason);
        } else {
            return Some(reason);
        }
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_complete_build_and_summarizes_nested_nix_errors() {
        let mut log = BuildLog::default();
        for n in 0..750 {
            log.progress("Nix Build", Some(&format!("copying {n}")));
        }
        log.progress("Nix Build", Some("error:\n  … while calling derivationStrict\n  error: missing package\n  at file:10"));
        let summary = log.finish(
            false,
            "Nix Build exited with status code 1\n\nRecent build output:".into(),
        );
        assert_eq!(
            summary,
            "missing package\nNix Build exited with status code 1"
        );
        assert_eq!(log.list.item_count(), 754);
        assert!(log.lines.join("\n").starts_with("copying 0\ncopying 1\n"));
        assert_eq!(log.lines.last().unwrap(), "  at file:10");
        log.progress("Other", Some("unrelated"));
        assert_eq!(log.lines.len(), 754);
        log.progress(
            "nixos-rebuild",
            Some("error: Failed assertions:\n- invalid setting"),
        );
        assert_eq!(log.lines.len(), 2);
        assert!(log
            .finish(false, "failed".into())
            .starts_with("- invalid setting"));
    }

    #[test]
    fn skips_cascading_failures_and_bounds_unicode() {
        let mut log = BuildLog::default();
        log.progress(
            "Nix Build",
            Some("error: disk full\nerror: 1 dependencies of derivation failed"),
        );
        assert_eq!(log.finish(false, "failed".into()), "disk full\nfailed");
        log.progress("Nix Build", Some(&"é".repeat(400)));
        assert_eq!(
            log.finish(false, "failed".into()),
            format!("{}…\nfailed", "é".repeat(280))
        );
    }
}
