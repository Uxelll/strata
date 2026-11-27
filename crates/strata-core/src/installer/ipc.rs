//! Scoped Privilege Elevation IPC for Installer & Target Repair Operations.
//!
//! Uses typed `serde_json` JSON-line frames (`@@STRATA_IPC_JSON@@{...}`) over stdout while
//! remaining backward-compatible with legacy pipe-delimited frames.

use crate::config::AppConfig;
use crate::installer::pipeline::{execute_install_pipeline, execute_repair_pipeline};
use crate::json::JsonValue;
use crate::lock::{is_root, priv_helper_command};
use crate::ProgressEvent;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

pub const IPC_JSON_PREFIX: &str = "@@STRATA_IPC_JSON@@";
pub const IPC_PROGRESS_PREFIX: &str = "@@STRATA_PROGRESS@@";
pub const IPC_OK_PREFIX: &str = "@@STRATA_RESULT_OK@@";
pub const IPC_ERR_PREFIX: &str = "@@STRATA_RESULT_ERR@@";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IpcMessage {
    Progress {
        percent: usize,
        phase: String,
        detail: String,
        #[serde(default)]
        log_line: Option<String>,
    },
    Ok {
        message: String,
    },
    Err {
        message: String,
    },
}

/// Encodes a typed [`IpcMessage`] into a single-line framed JSON string.
pub fn encode_ipc_message(msg: &IpcMessage) -> String {
    let payload = serde_json::to_string(msg).unwrap_or_else(|_| {
        r#"{"kind":"err","message":"internal IPC serialization failure"}"#.to_string()
    });
    format!("{}{}", IPC_JSON_PREFIX, payload)
}

/// Decodes either a typed JSON-line IPC frame or a legacy prefix frame.
pub fn decode_ipc_message(line: &str, last_pct: usize, last_phase: &str) -> Option<IpcMessage> {
    if let Some(json_str) = line.strip_prefix(IPC_JSON_PREFIX) {
        if let Ok(msg) = serde_json::from_str::<IpcMessage>(json_str) {
            return Some(msg);
        }
    }
    if let Some(rest) = line.strip_prefix(IPC_PROGRESS_PREFIX) {
        let mut parts = rest.splitn(4, '|');
        let percent = parts
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(last_pct);
        let phase = parts.next().unwrap_or(last_phase).to_string();
        let detail = parts.next().unwrap_or("").to_string();
        let log_line = parts
            .next()
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        return Some(IpcMessage::Progress {
            percent,
            phase,
            detail,
            log_line,
        });
    }
    if let Some(msg) = line.strip_prefix(IPC_OK_PREFIX) {
        return Some(IpcMessage::Ok {
            message: msg.replace("\\n", "\n"),
        });
    }
    if let Some(msg) = line.strip_prefix(IPC_ERR_PREFIX) {
        return Some(IpcMessage::Err {
            message: msg.replace("\\n", "\n"),
        });
    }
    None
}

fn run_elevated_helper_ipc(
    op: &str,
    args: &[&str],
    stdin_payload: Option<&[u8]>,
    default_phase: &str,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    let mut cmd = priv_helper_command(true, op, args)?;
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_payload.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "failed to elevate strata-priv-helper for '{}' (ensure sudo or pkexec is available): {}",
            op, e
        )
    })?;

    let mut write_err: Option<io::Error> = None;
    if let Some(payload) = stdin_payload {
        if let Some(mut sin) = child.stdin.take() {
            if let Err(e) = sin.write_all(payload) {
                if e.kind() != io::ErrorKind::BrokenPipe {
                    write_err = Some(e);
                }
            }
            let _ = sin.flush();
            drop(sin);
        }
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = std::sync::mpsc::channel::<String>();

    if let Some(out) = stdout {
        let tx_out = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tx_out.send(line);
            }
        });
    }
    if let Some(err) = stderr {
        let tx_err = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                let _ = tx_err.send(line);
            }
        });
    }
    drop(tx);

    let mut ok_result: Option<String> = None;
    let mut err_result: Option<String> = None;
    let mut recent: VecDeque<String> = VecDeque::with_capacity(32);
    let mut last_pct: usize = 5;
    let mut last_phase = default_phase.to_string();
    let mut exit_status: Option<std::process::ExitStatus> = None;
    let mut exited_at: Option<Instant> = None;

    let mut process_line = |line: String,
                            ok_result: &mut Option<String>,
                            err_result: &mut Option<String>,
                            recent: &mut VecDeque<String>,
                            last_pct: &mut usize,
                            last_phase: &mut String| {
        match decode_ipc_message(&line, *last_pct, last_phase) {
            Some(IpcMessage::Progress {
                percent,
                phase,
                detail,
                log_line,
            }) => {
                *last_pct = percent;
                *last_phase = phase.clone();
                on_progress(ProgressEvent {
                    percent,
                    phase,
                    detail,
                    log_line,
                });
            }
            Some(IpcMessage::Ok { message }) => {
                *ok_result = Some(message);
            }
            Some(IpcMessage::Err { message }) => {
                *err_result = Some(message);
            }
            None => {
                if recent.len() >= 30 {
                    recent.pop_front();
                }
                recent.push_back(line.clone());
                on_progress(ProgressEvent {
                    percent: *last_pct,
                    phase: last_phase.clone(),
                    detail: line.chars().take(120).collect(),
                    log_line: Some(line),
                });
            }
        }
    };

    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                process_line(
                    line,
                    &mut ok_result,
                    &mut err_result,
                    &mut recent,
                    &mut last_pct,
                    &mut last_phase,
                );
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if exit_status.is_none() {
                    if let Ok(Some(st)) = child.try_wait() {
                        exit_status = Some(st);
                        exited_at = Some(Instant::now());
                    }
                }
                if let Some(ex_at) = exited_at {
                    if ex_at.elapsed() >= Duration::from_millis(400)
                        || ok_result.is_some()
                        || err_result.is_some()
                    {
                        while let Ok(line) = rx.try_recv() {
                            process_line(
                                line,
                                &mut ok_result,
                                &mut err_result,
                                &mut recent,
                                &mut last_pct,
                                &mut last_phase,
                            );
                        }
                        break;
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let status = match exit_status {
        Some(st) => st,
        None => child
            .wait()
            .map_err(|e| format!("failed waiting for privileged installer helper: {}", e))?,
    };

    if let Some(err) = err_result {
        return Err(err);
    }
    if status.success() {
        if let Some(e) = write_err {
            return Err(format!(
                "failed to write install plan to privileged helper: {}",
                e
            ));
        }
        return Ok(ok_result.unwrap_or_else(|| "Operation completed successfully.".into()));
    }
    let tail = if recent.is_empty() {
        if let Some(e) = write_err {
            format!(
                "Privileged installer helper exited with status {} ({})",
                status, e
            )
        } else {
            format!("Privileged installer helper exited with status {}", status)
        }
    } else {
        recent.into_iter().collect::<Vec<_>>().join("\n")
    };
    Err(tail)
}

/// Runs the installation pipeline directly when already root (or dry-run), or
/// automatically elevates ONLY the standalone zero-GUI `strata-priv-helper` backend
/// via passwordless `sudo -n` / `pkexec` while streaming the plan over stdin pipe.
pub fn execute_install_with_elevation(
    cfg: &AppConfig,
    raw_preseed: &JsonValue,
    target_root: &Path,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    if cfg.dry_run.value || is_root() {
        return execute_install_pipeline(cfg, raw_preseed, target_root, on_progress);
    }

    let payload = format!("{}\n", raw_preseed.to_string_pretty());

    on_progress(ProgressEvent {
        percent: 3,
        phase: "Privilege Elevation".into(),
        detail: "Launching zero-GUI privileged StrataOS installer helper...".into(),
        log_line: Some(
            ":: Elevating zero-GUI strata-priv-helper (GUI remains unprivileged)".into(),
        ),
    });

    let target_str = target_root.display().to_string();
    let resolved_flake =
        fs::canonicalize(&cfg.flake_dir.value).unwrap_or_else(|_| cfg.flake_dir.value.clone());
    let flake_str = resolved_flake.display().to_string();
    run_elevated_helper_ipc(
        "exec-install",
        &["--target-root", &target_str, "--flake-dir", &flake_str],
        Some(payload.as_bytes()),
        "Installing StrataOS",
        on_progress,
    )
}

/// Runs the target repair pipeline directly when root (or dry-run), or elevates
/// the standalone zero-GUI `strata-priv-helper` backend automatically.
pub fn execute_repair_with_elevation(
    cfg: &AppConfig,
    target_root: &Path,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    if cfg.dry_run.value || is_root() {
        return execute_repair_pipeline(cfg, target_root, on_progress);
    }

    on_progress(ProgressEvent {
        percent: 5,
        phase: "Privilege Elevation".into(),
        detail: "Launching zero-GUI privileged StrataOS repair helper...".into(),
        log_line: Some(":: Elevating zero-GUI strata-priv-helper for repair".into()),
    });

    let target_str = target_root.display().to_string();
    let resolved_flake =
        fs::canonicalize(&cfg.flake_dir.value).unwrap_or_else(|_| cfg.flake_dir.value.clone());
    let flake_str = resolved_flake.display().to_string();
    run_elevated_helper_ipc(
        "exec-repair",
        &["--target-root", &target_str, "--flake-dir", &flake_str],
        None,
        "Repairing StrataOS",
        on_progress,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_typed_jsonl_ipc_roundtrip_preserves_pipes_and_newlines() {
        let prog = IpcMessage::Progress {
            percent: 42,
            phase: "Phase 2 | Disko".into(),
            detail: "Formatting\nBtrfs".into(),
            log_line: Some("a|b|c".into()),
        };
        let encoded = encode_ipc_message(&prog);
        assert!(!encoded.contains('\n'));
        assert_eq!(decode_ipc_message(&encoded, 0, ""), Some(prog));

        let ok = IpcMessage::Ok {
            message: "Installed\nLine 2".into(),
        };
        assert_eq!(
            decode_ipc_message(&encode_ipc_message(&ok), 0, ""),
            Some(ok)
        );

        let err = IpcMessage::Err {
            message: "Failed | detail\nmore".into(),
        };
        assert_eq!(
            decode_ipc_message(&encode_ipc_message(&err), 0, ""),
            Some(err)
        );

        // Legacy fallback still decodes
        assert_eq!(
            decode_ipc_message("@@STRATA_RESULT_OK@@done\\nnow", 0, ""),
            Some(IpcMessage::Ok {
                message: "done\nnow".into()
            })
        );
        assert_eq!(decode_ipc_message("plain stdout log line", 10, "p"), None);
    }
}
