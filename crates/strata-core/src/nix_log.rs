//! Structured Nix `--log-format internal-json` (`@nix {...}`) Stream Parser.
//!
//! Decodes Nix's machine-readable JSON log lines while gracefully handling plain-text
//! output from wrappers (`nixos-rebuild`, `nixos-install`, `disko`).

use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NixLogEvent {
    BuildStart { drv: String },
    CopyPathStart { path: String },
    SubstituteStart { path: String },
    Message { text: String, is_error: bool },
    Plain(String),
}

#[derive(Deserialize)]
struct RawNixLog<'a> {
    action: &'a str,
    #[serde(default)]
    msg: Option<String>,
    #[serde(default)]
    level: Option<u8>,
    #[serde(rename = "type", default)]
    activity_type: Option<u32>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    fields: Option<Vec<serde_json::Value>>,
}

/// Strips ANSI CSI (`\x1b[...`) and OSC (`\x1b]...`) escape sequences from log text.
pub fn strip_ansi(input: &str) -> String {
    if !input.contains('\x1b') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    let _ = chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    let _ = chars.next();
                    while let Some(next) = chars.next() {
                        if next == '\x07' {
                            break;
                        }
                        if next == '\x1b' && chars.peek() == Some(&'\\') {
                            let _ = chars.next();
                            break;
                        }
                    }
                }
                _ => out.push(c),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Parses a single stderr/stdout line emitted by Nix (with or without `--log-format internal-json`).
/// Returns `None` for noisy low-level internal-json events (e.g. `stop`, `setPhase`, `result` ticks)
/// that do not carry user-facing status lines.
pub fn parse_nix_log_line(line: &str) -> Option<NixLogEvent> {
    let trimmed = line.trim();
    let Some(json_part) = trimmed.strip_prefix("@nix ") else {
        return Some(NixLogEvent::Plain(strip_ansi(line)));
    };

    let Ok(raw) = serde_json::from_str::<RawNixLog<'_>>(json_part) else {
        return Some(NixLogEvent::Plain(strip_ansi(line)));
    };

    match raw.action {
        "result" if matches!(raw.activity_type, Some(101 | 107)) => raw
            .fields?
            .first()?
            .as_str()
            .map(|line| NixLogEvent::Plain(strip_ansi(line))),
        "msg" => {
            let text = strip_ansi(raw.msg.unwrap_or_default().trim());
            if text.is_empty() {
                None
            } else {
                // Nix log levels: 0 = error, 1 = warn, 2 = notice, 3 = info, ...
                let is_error = raw.level == Some(0);
                Some(NixLogEvent::Message { text, is_error })
            }
        }
        "start" => {
            let first_field = raw
                .fields
                .as_ref()
                .and_then(|f| f.first())
                .and_then(|v| v.as_str())
                .unwrap_or("");
            // Nix ActivityType enum: 105 = actBuild, 100 = actCopyPath, 106 = actSubstitute, 101 = actFileTransfer
            match raw.activity_type {
                Some(105) => {
                    let drv = first_field
                        .rsplit('/')
                        .next()
                        .filter(|s| !s.is_empty())
                        .or(raw.text.as_deref())
                        .unwrap_or("derivation")
                        .to_string();
                    Some(NixLogEvent::BuildStart { drv })
                }
                Some(100) => {
                    let path = first_field
                        .rsplit('/')
                        .next()
                        .filter(|s| !s.is_empty())
                        .or(raw.text.as_deref())
                        .unwrap_or("store path")
                        .to_string();
                    Some(NixLogEvent::CopyPathStart { path })
                }
                Some(106) | Some(101) => {
                    let path = first_field
                        .rsplit('/')
                        .next()
                        .filter(|s| !s.is_empty())
                        .or(raw.text.as_deref())
                        .unwrap_or("substitute")
                        .to_string();
                    Some(NixLogEvent::SubstituteStart { path })
                }
                _ => {
                    let text = strip_ansi(raw.text.unwrap_or_default().trim());
                    if text.is_empty() {
                        None
                    } else {
                        Some(NixLogEvent::Message {
                            text,
                            is_error: false,
                        })
                    }
                }
            }
        }
        _ => None,
    }
}

/// Converts a [`NixLogEvent`] into a clean user-facing log line.
pub fn format_nix_log_event(ev: &NixLogEvent) -> String {
    match ev {
        NixLogEvent::BuildStart { drv } => format!("building '{}'...", drv),
        NixLogEvent::CopyPathStart { path } => format!("copying path '{}'...", path),
        NixLogEvent::SubstituteStart { path } => format!("downloading '{}'...", path),
        NixLogEvent::Message { text, .. } => text.clone(),
        NixLogEvent::Plain(s) => s.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_nix_internal_json_events() {
        assert_eq!(
            parse_nix_log_line(r#"@nix {"action":"result","fields":["compiler output"],"type":101}"#),
            Some(NixLogEvent::Plain("compiler output".into()))
        );
        assert_eq!(
            parse_nix_log_line(r#"@nix {"action":"result","fields":[1,2],"type":105}"#),
            None
        );
        let build = r#"@nix {"action":"start","id":12,"level":0,"parent":0,"text":"building '/nix/store/abc-foo.drv'","type":105,"fields":["/nix/store/abc-foo.drv","",1,1]}"#;
        assert_eq!(
            parse_nix_log_line(build),
            Some(NixLogEvent::BuildStart {
                drv: "abc-foo.drv".into()
            })
        );

        let copy = r#"@nix {"action":"start","id":13,"level":0,"parent":0,"text":"copying path '/nix/store/xyz-pkg'","type":100,"fields":["/nix/store/xyz-pkg","https://cache.nixos.org"]}"#;
        assert_eq!(
            parse_nix_log_line(copy),
            Some(NixLogEvent::CopyPathStart {
                path: "xyz-pkg".into()
            })
        );

        let err = r#"@nix {"action":"msg","level":0,"msg":"error: attribute 'missing' missing"}"#;
        assert_eq!(
            parse_nix_log_line(err),
            Some(NixLogEvent::Message {
                text: "error: attribute 'missing' missing".into(),
                is_error: true,
            })
        );

        let stop = r#"@nix {"action":"stop","id":12}"#;
        assert_eq!(parse_nix_log_line(stop), None);

        assert_eq!(
            parse_nix_log_line("setting up /etc..."),
            Some(NixLogEvent::Plain("setting up /etc...".into()))
        );
    }

    #[test]
    fn test_strip_ansi_removes_nix_color_codes() {
        let colored = r#"@nix {"action":"msg","level":0,"msg":"\u001b[31;1merror:\u001b[0m Cannot build '\u001b[35;1m/nix/store/abc-foo.drv\u001b[0m'."}"#;
        assert_eq!(
            parse_nix_log_line(colored),
            Some(NixLogEvent::Message {
                text: "error: Cannot build '/nix/store/abc-foo.drv'.".into(),
                is_error: true,
            })
        );
        assert_eq!(
            parse_nix_log_line("\x1b[31;1merror:\x1b[0m plain"),
            Some(NixLogEvent::Plain("error: plain".into()))
        );
        // OSC 8 hyperlinks terminated by BEL (\x07) and ST (\x1b\\)
        assert_eq!(
            strip_ansi("\x1b]8;;https://nixos.org\x07NixOS\x1b]8;;\x07"),
            "NixOS"
        );
        assert_eq!(
            strip_ansi("\x1b]8;;https://nixos.org\x1b\\NixOS\x1b]8;;\x1b\\"),
            "NixOS"
        );
    }
}
