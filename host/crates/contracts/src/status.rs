//! Result shapes of the daemon methods and of the CLI's `daemon` commands.
//!
//! `DaemonStatus` is shared by the daemon's answer and by the CLI's
//! not-running answer, so the two never drift: all six keys are always
//! present, and the five other than `running` are `null` when nothing
//! answered.

use serde::{Deserialize, Serialize};

/// What `daemon.status` answers, and what the CLI renders for `start`/`status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonStatus {
    /// Whether a daemon answered; the only key that is never `null`.
    pub running: bool,
    /// Process id of the answering daemon.
    pub pid: Option<u32>,
    /// RFC 3339 UTC start time of the answering daemon.
    pub started_at: Option<String>,
    /// Socket path the daemon listens on.
    pub endpoint: Option<String>,
    /// IPC protocol version the daemon speaks.
    pub protocol: Option<u16>,
    /// Client connections open while the request was handled, this one included.
    pub connections: Option<u32>,
}

impl DaemonStatus {
    /// The answer when nothing answered the endpoint.
    #[must_use]
    pub fn not_running() -> Self {
        Self {
            running: false,
            pid: None,
            started_at: None,
            endpoint: None,
            protocol: None,
            connections: None,
        }
    }
}

/// What `daemon.stop` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopResult {
    /// Whether a daemon was stopped.
    pub stopped: bool,
    /// Process id of the daemon that was stopped.
    pub pid: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::DaemonStatus;

    #[test]
    fn running_status_serializes_exactly_these_six_keys() {
        let status = DaemonStatus {
            running: true,
            pid: Some(1234),
            started_at: Some("2026-11-09T08:12:31Z".to_owned()),
            endpoint: Some("/run/user/1000/hand-1000/daemon.sock".to_owned()),
            protocol: Some(1),
            connections: Some(2),
        };
        let encoded = serde_json::to_string(&status).expect("a status serializes");
        let value: serde_json::Value = serde_json::from_str(&encoded).expect("a status parses");
        let object = value.as_object().expect("a status is an object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "connections",
                "endpoint",
                "pid",
                "protocol",
                "running",
                "started_at"
            ]
        );
    }

    #[test]
    fn not_running_status_keeps_the_five_other_keys_as_null() {
        let encoded =
            serde_json::to_string(&DaemonStatus::not_running()).expect("a status serializes");
        assert_eq!(
            encoded,
            concat!(
                r#"{"running":false,"pid":null,"started_at":null,"#,
                r#""endpoint":null,"protocol":null,"connections":null}"#
            )
        );
    }
}
