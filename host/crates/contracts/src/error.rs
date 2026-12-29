//! The error payload every failure carries.
//!
//! A failure crossing the IPC boundary or leaving the CLI is one object with a
//! stable `kind`, a human `message` and, when a next step is known, a `hint`.
//! `kind` is the part scripts and callers branch on, so its wire spelling is
//! frozen and asserted literally.

use serde::{Deserialize, Serialize};

/// Stable identifier for a failure, independent of the wording of `message`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorKind {
    /// Nothing answers the endpoint although a daemon was expected.
    DaemonNotRunning,
    /// A daemon already owns the endpoint.
    DaemonAlreadyRunning,
    /// A spawned daemon did not answer within the readiness budget.
    DaemonStartTimeout,
    /// The endpoint exists but cannot be talked to.
    IpcUnavailable,
    /// Identity configuration is unreadable, malformed or conflicting.
    ConfigInvalid,
    /// USB serial metadata could not be enumerated or projected.
    DeviceDiscoveryFailed,
    /// A plugin package could not be delivered to a board and confirmed.
    DeviceProvisionFailed,
    /// Channels cannot be attributed to exactly one board and one complete bridge.
    ChannelAttributionAmbiguous,
    /// No bound DUT or channel matches the request.
    ChannelNotFound,
    /// The channel has no open port, so nothing can be written.
    ChannelOffline,
    /// One attachment fell more than its delivery bound behind and was closed,
    /// or a plugin script outlived the budget its run was given.
    ChannelClientTooSlow,
    /// The channel is lent to another owner, or a lease request conflicts with one.
    ChannelLent,
    /// A byte stream that is not valid JSON.
    ParseError,
    /// Valid JSON that is not a JSON-RPC 2.0 request.
    InvalidRequest,
    /// A method the daemon does not implement.
    UnknownMethod,
    /// A failure inside the daemon that is not the caller's fault.
    Internal,
}

impl ErrorKind {
    /// Every kind: the five pre-device kinds first, then the eight domain kinds,
    /// then the three protocol kinds.
    pub const ALL: [ErrorKind; 16] = [
        ErrorKind::DaemonNotRunning,
        ErrorKind::DaemonAlreadyRunning,
        ErrorKind::DaemonStartTimeout,
        ErrorKind::IpcUnavailable,
        ErrorKind::Internal,
        ErrorKind::ConfigInvalid,
        ErrorKind::DeviceDiscoveryFailed,
        ErrorKind::DeviceProvisionFailed,
        ErrorKind::ChannelAttributionAmbiguous,
        ErrorKind::ChannelNotFound,
        ErrorKind::ChannelOffline,
        ErrorKind::ChannelClientTooSlow,
        ErrorKind::ChannelLent,
        ErrorKind::ParseError,
        ErrorKind::InvalidRequest,
        ErrorKind::UnknownMethod,
    ];

    /// The wire string, identical to what `serde` produces.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            ErrorKind::DaemonNotRunning => "daemon-not-running",
            ErrorKind::DaemonAlreadyRunning => "daemon-already-running",
            ErrorKind::DaemonStartTimeout => "daemon-start-timeout",
            ErrorKind::IpcUnavailable => "ipc-unavailable",
            ErrorKind::ConfigInvalid => "config-invalid",
            ErrorKind::DeviceDiscoveryFailed => "device-discovery-failed",
            ErrorKind::DeviceProvisionFailed => "device-provision-failed",
            ErrorKind::ChannelAttributionAmbiguous => "channel-attribution-ambiguous",
            ErrorKind::ChannelNotFound => "channel-not-found",
            ErrorKind::ChannelOffline => "channel-offline",
            ErrorKind::ChannelClientTooSlow => "channel-client-too-slow",
            ErrorKind::ChannelLent => "channel-lent",
            ErrorKind::Internal => "internal",
            ErrorKind::ParseError => "parse-error",
            ErrorKind::InvalidRequest => "invalid-request",
            ErrorKind::UnknownMethod => "unknown-method",
        }
    }

    /// The JSON-RPC code this kind is pinned to, when it is a protocol failure.
    ///
    /// The pairing is one to one: `parse-error` is `-32700`, `invalid-request`
    /// is `-32600` and `unknown-method` is `-32601`; the client-side, domain and
    /// `internal` kinds carry no code of their own.
    #[must_use]
    pub const fn rpc_code(self) -> Option<i64> {
        match self {
            ErrorKind::ParseError => Some(crate::rpc::PARSE_ERROR),
            ErrorKind::InvalidRequest => Some(crate::rpc::INVALID_REQUEST),
            ErrorKind::UnknownMethod => Some(crate::rpc::METHOD_NOT_FOUND),
            ErrorKind::DaemonNotRunning
            | ErrorKind::DaemonAlreadyRunning
            | ErrorKind::DaemonStartTimeout
            | ErrorKind::IpcUnavailable
            | ErrorKind::ConfigInvalid
            | ErrorKind::DeviceDiscoveryFailed
            | ErrorKind::DeviceProvisionFailed
            | ErrorKind::ChannelAttributionAmbiguous
            | ErrorKind::ChannelNotFound
            | ErrorKind::ChannelOffline
            | ErrorKind::ChannelClientTooSlow
            | ErrorKind::ChannelLent
            | ErrorKind::Internal => None,
        }
    }

    /// The JSON-RPC error message a protocol kind is answered with (rewordable);
    /// every other kind falls back to `internal error`.
    #[must_use]
    pub const fn protocol_message(self) -> &'static str {
        match self {
            ErrorKind::ParseError => "parse error",
            ErrorKind::InvalidRequest => "invalid request",
            ErrorKind::UnknownMethod => "method not found",
            ErrorKind::DaemonNotRunning
            | ErrorKind::DaemonAlreadyRunning
            | ErrorKind::DaemonStartTimeout
            | ErrorKind::IpcUnavailable
            | ErrorKind::ConfigInvalid
            | ErrorKind::DeviceDiscoveryFailed
            | ErrorKind::DeviceProvisionFailed
            | ErrorKind::ChannelAttributionAmbiguous
            | ErrorKind::ChannelNotFound
            | ErrorKind::ChannelOffline
            | ErrorKind::ChannelClientTooSlow
            | ErrorKind::ChannelLent
            | ErrorKind::Internal => "internal error",
        }
    }

    /// The kind a JSON-RPC code is pinned to, when it is a protocol failure.
    #[must_use]
    pub const fn from_rpc_code(code: i64) -> Option<Self> {
        match code {
            crate::rpc::PARSE_ERROR => Some(ErrorKind::ParseError),
            crate::rpc::INVALID_REQUEST => Some(ErrorKind::InvalidRequest),
            crate::rpc::METHOD_NOT_FOUND => Some(ErrorKind::UnknownMethod),
            _ => None,
        }
    }
}

impl std::fmt::Display for ErrorKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The payload carried by an error, on stderr and in JSON-RPC `error.data`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorPayload {
    /// Stable kind; see [`ErrorKind`].
    pub kind: ErrorKind,
    /// Human-readable explanation, safe to reword.
    pub message: String,
    /// Suggested next step, when one is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl ErrorPayload {
    /// A payload without a hint.
    #[must_use]
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            hint: None,
        }
    }

    /// The same payload with a next step attached.
    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::ErrorKind;
    use crate::rpc::{
        DOMAIN_ERROR, INTERNAL_ERROR, INVALID_REQUEST, METHOD_NOT_FOUND, PARSE_ERROR,
    };

    /// Every kind's wire string is pinned literally, because both ends share the
    /// constant and a rename would otherwise be invisible to every round trip.
    /// The table also pins which kinds carry a protocol code.
    #[test]
    fn every_kind_wire_string_is_literal() {
        for (case, kind, wire, code) in [
            (
                "daemon-not-running",
                ErrorKind::DaemonNotRunning,
                "daemon-not-running",
                None,
            ),
            (
                "daemon-already-running",
                ErrorKind::DaemonAlreadyRunning,
                "daemon-already-running",
                None,
            ),
            (
                "daemon-start-timeout",
                ErrorKind::DaemonStartTimeout,
                "daemon-start-timeout",
                None,
            ),
            (
                "ipc-unavailable",
                ErrorKind::IpcUnavailable,
                "ipc-unavailable",
                None,
            ),
            ("internal", ErrorKind::Internal, "internal", None),
            (
                "config-invalid",
                ErrorKind::ConfigInvalid,
                "config-invalid",
                None,
            ),
            (
                "device-discovery-failed",
                ErrorKind::DeviceDiscoveryFailed,
                "device-discovery-failed",
                None,
            ),
            (
                "device-provision-failed",
                ErrorKind::DeviceProvisionFailed,
                "device-provision-failed",
                None,
            ),
            (
                "channel-attribution-ambiguous",
                ErrorKind::ChannelAttributionAmbiguous,
                "channel-attribution-ambiguous",
                None,
            ),
            (
                "channel-not-found",
                ErrorKind::ChannelNotFound,
                "channel-not-found",
                None,
            ),
            (
                "channel-offline",
                ErrorKind::ChannelOffline,
                "channel-offline",
                None,
            ),
            (
                "channel-client-too-slow",
                ErrorKind::ChannelClientTooSlow,
                "channel-client-too-slow",
                None,
            ),
            ("channel-lent", ErrorKind::ChannelLent, "channel-lent", None),
            (
                "parse-error",
                ErrorKind::ParseError,
                "parse-error",
                Some(PARSE_ERROR),
            ),
            (
                "invalid-request",
                ErrorKind::InvalidRequest,
                "invalid-request",
                Some(INVALID_REQUEST),
            ),
            (
                "unknown-method",
                ErrorKind::UnknownMethod,
                "unknown-method",
                Some(METHOD_NOT_FOUND),
            ),
        ] {
            assert_eq!(kind.as_str(), wire, "case {case}: the literal wire string");
            let encoded = serde_json::to_string(&kind).expect("a kind serializes");
            assert_eq!(
                encoded,
                format!("\"{wire}\""),
                "case {case}: serde writes the wire string"
            );
            let decoded: ErrorKind = serde_json::from_str(&encoded).expect("a kind parses");
            assert_eq!(decoded, kind, "case {case}: the kind round-trips");
            assert_eq!(
                kind.rpc_code(),
                code,
                "case {case}: only a protocol kind carries a code"
            );
        }
        assert_eq!(
            ErrorKind::ALL.len(),
            16,
            "sixteen kinds, no more and no fewer"
        );
        assert!(
            ErrorKind::ALL.contains(&ErrorKind::DeviceProvisionFailed),
            "the provision failure is part of the published set"
        );
    }

    /// `-32000` is the one code domain failures share and it pairs with no kind,
    /// so the protocol pairing and the internal-error code stay as they were.
    #[test]
    fn protocol_codes_pair_one_to_one_with_their_kinds() {
        assert_eq!(PARSE_ERROR, -32700, "case parse-error: the literal code");
        assert_eq!(
            INVALID_REQUEST, -32600,
            "case invalid-request: the literal code"
        );
        assert_eq!(
            METHOD_NOT_FOUND, -32601,
            "case unknown-method: the literal code"
        );
        assert_eq!(DOMAIN_ERROR, -32000, "case domain: the one shared code");
        assert_eq!(
            INTERNAL_ERROR, -32603,
            "case internal: the internal-fault code"
        );

        for (case, kind, code) in [
            ("parse-error", ErrorKind::ParseError, PARSE_ERROR),
            (
                "invalid-request",
                ErrorKind::InvalidRequest,
                INVALID_REQUEST,
            ),
            ("unknown-method", ErrorKind::UnknownMethod, METHOD_NOT_FOUND),
        ] {
            assert_eq!(
                kind.rpc_code(),
                Some(code),
                "case {case}: the kind is pinned to its code"
            );
            assert_eq!(
                ErrorKind::from_rpc_code(code),
                Some(kind),
                "case {case}: the code names the kind back"
            );
        }

        for kind in [
            ErrorKind::DaemonNotRunning,
            ErrorKind::DaemonAlreadyRunning,
            ErrorKind::DaemonStartTimeout,
            ErrorKind::IpcUnavailable,
            ErrorKind::Internal,
            ErrorKind::ConfigInvalid,
            ErrorKind::DeviceDiscoveryFailed,
            ErrorKind::DeviceProvisionFailed,
            ErrorKind::ChannelAttributionAmbiguous,
            ErrorKind::ChannelNotFound,
            ErrorKind::ChannelOffline,
            ErrorKind::ChannelClientTooSlow,
            ErrorKind::ChannelLent,
        ] {
            assert_eq!(
                kind.rpc_code(),
                None,
                "case {kind}: a client-side, domain or internal kind carries no protocol code"
            );
        }
        assert_eq!(
            ErrorKind::from_rpc_code(DOMAIN_ERROR),
            None,
            "case domain: -32000 names no kind"
        );
        assert_eq!(
            ErrorKind::from_rpc_code(INTERNAL_ERROR),
            None,
            "case internal: -32603 names no kind"
        );
        for code in [-1_i64, -32602, -32603, -32000, 0] {
            assert_eq!(
                ErrorKind::from_rpc_code(code),
                None,
                "case {code}: no kind is pinned to this code"
            );
        }
    }

    /// A domain failure keeps all three payload fields, so the daemon's `data`
    /// survives the wire unchanged.
    #[test]
    fn error_contract_domain_payload_round_trips() {
        use super::ErrorPayload;

        let payload = ErrorPayload::new(ErrorKind::ConfigInvalid, "duplicate hw_id")
            .with_hint("edit one of the files");
        let encoded = serde_json::to_string(&payload).expect("a payload serializes");
        assert_eq!(
            encoded,
            concat!(
                r#"{"kind":"config-invalid","message":"duplicate hw_id","#,
                r#""hint":"edit one of the files"}"#
            )
        );
        let decoded: ErrorPayload = serde_json::from_str(&encoded).expect("a payload parses");
        assert_eq!(decoded, payload);
    }
}
