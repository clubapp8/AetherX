//! `--control stdio`: a host program drives the core with one JSON object per line on
//! stdin and reads events the same way from stdout. Logs stay on stderr.
//!
//! Commands: {"cmd":"status"}, {"cmd":"network_changed"}, {"cmd":"stop"}.
//! Closing stdin also stops the core, so it does not outlive its host.

use std::io::{BufRead, Write};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::{mpsc, Notify};

use crate::error::{AetherError, Result};

const SETTING: &str = "AETHER_CONTROL";
const POLL: Duration = Duration::from_millis(500);

static STOP: Notify = Notify::const_new();

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum Command {
    Status,
    NetworkChanged,
    Stop,
}

fn setting() -> String {
    crate::settings::var(SETTING)
        .map(|v| v.trim().to_ascii_lowercase())
        .unwrap_or_default()
}

pub(crate) fn enabled() -> bool {
    setting() == "stdio"
}

pub(crate) fn check_setting() -> Result<()> {
    match setting().as_str() {
        "" | "stdio" => Ok(()),
        other => Err(AetherError::Other(format!(
            "unknown --control '{other}': only 'stdio' is supported"
        ))),
    }
}

/// Resolves once the host has asked the core to stop.
pub(crate) async fn stop_requested() {
    STOP.notified().await;
}

fn parse(line: &str) -> std::result::Result<Command, String> {
    serde_json::from_str(line).map_err(|e| format!("bad command: {e}"))
}

fn send(event: &str, data: Value) {
    let mut out = std::io::stdout().lock();
    // A host that has gone away is noticed on stdin.
    let _ = writeln!(out, "{}", json!({ "event": event, "data": data }));
    let _ = out.flush();
}

fn status() -> Value {
    serde_json::to_value(crate::control::snapshot()).unwrap_or_else(|_| json!({}))
}

/// The parts of the status whose change is worth telling without being asked.
fn headline(status: &Value) -> [Value; 4] {
    ["ready", "state", "peer", "network_state"].map(|key| status[key].clone())
}

pub(crate) fn spawn() -> tokio::task::AbortHandle {
    let (lines, mut commands) = mpsc::unbounded_channel::<String>();
    // A plain thread: a pending read must not hold up the runtime's shutdown.
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        let mut told = None;
        let mut tick = tokio::time::interval(POLL);
        loop {
            tokio::select! {
                _ = tick.tick() => {
                    let now = status();
                    let head = headline(&now);
                    if told.as_ref() != Some(&head) {
                        told = Some(head);
                        send("status", now);
                    }
                }
                line = commands.recv() => match line.as_deref().map(str::trim) {
                    None => break,
                    Some("") => {}
                    Some(line) => match parse(line) {
                        Ok(Command::Status) => send("status", status()),
                        Ok(Command::NetworkChanged) => {
                            crate::context::notify_cli_network_changed();
                        }
                        Ok(Command::Stop) => break,
                        Err(e) => send("error", json!({ "message": e })),
                    },
                },
            }
        }
        send("stopping", json!({}));
        STOP.notify_one();
    })
    .abort_handle()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_read_from_json_lines() {
        assert_eq!(parse(r#"{"cmd":"status"}"#), Ok(Command::Status));
        assert_eq!(
            parse(r#"{"cmd":"network_changed"}"#),
            Ok(Command::NetworkChanged)
        );
        assert_eq!(parse(r#"{"cmd":"stop"}"#), Ok(Command::Stop));
        assert!(parse(r#"{"cmd":"reboot"}"#).is_err());
        assert!(parse("stop").is_err());
    }
}
