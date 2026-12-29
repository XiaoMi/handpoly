//! JSON-RPC 2.0 envelopes as they travel over the endpoint.
//!
//! One object per line, UTF-8, `\n`-terminated. Only the members this SDK uses
//! are modelled: `jsonrpc`, `id`, `method`, `params` on the way in and
//! `result`/`error` on the way out. A request without an `id` is a
//! notification, so the member is omitted; an error response always carries
//! `id`, `null` when the request could not be read.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{ErrorKind, ErrorPayload};

/// The only protocol version this SDK speaks.
pub const JSONRPC_VERSION: &str = "2.0";

/// A byte stream that is not valid JSON.
pub const PARSE_ERROR: i64 = -32700;

/// Valid JSON that is not a JSON-RPC 2.0 request.
pub const INVALID_REQUEST: i64 = -32600;

/// A method the daemon does not implement.
pub const METHOD_NOT_FOUND: i64 = -32601;

/// A failure inside the daemon that is not the caller's fault.
pub const INTERNAL_ERROR: i64 = -32603;

/// A caller-facing domain failure: a valid request that cannot be completed
/// because of configuration or hardware state.
///
/// Domain kinds carry no protocol code of their own; this one code covers them
/// and `error.data` distinguishes them. `-32603` stays reserved for actual
/// internal faults.
pub const DOMAIN_ERROR: i64 = -32000;

/// A failure kind that is pinned to a JSON-RPC protocol code.
///
/// The newtype is the guard: a client-side kind has no protocol code, so it
/// cannot be turned into one of these, and a response whose code contradicts its
/// kind is unrepresentable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct ProtocolKind(ErrorKind);

impl ProtocolKind {
    /// A byte stream that is not valid JSON.
    pub const PARSE_ERROR: Self = Self(ErrorKind::ParseError);
    /// Valid JSON that is not a JSON-RPC 2.0 request.
    pub const INVALID_REQUEST: Self = Self(ErrorKind::InvalidRequest);
    /// A method the daemon does not implement.
    pub const UNKNOWN_METHOD: Self = Self(ErrorKind::UnknownMethod);

    /// The kind on the wire.
    #[must_use]
    pub const fn kind(self) -> ErrorKind {
        self.0
    }

    /// The JSON-RPC code this kind is pinned to.
    #[must_use]
    pub const fn code(self) -> i64 {
        match self.0.rpc_code() {
            Some(code) => code,
            None => INTERNAL_ERROR,
        }
    }

    /// The JSON-RPC error message this kind is answered with (rewordable).
    #[must_use]
    pub const fn message(self) -> &'static str {
        self.0.protocol_message()
    }
}

impl std::fmt::Display for ProtocolKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0.as_str())
    }
}

/// A request or response identifier as the wire carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RequestId {
    /// Numeric identifier, the form this SDK sends.
    Number(i64),
    /// String identifier, accepted for other JSON-RPC clients.
    String(String),
}

/// One request line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// Always [`JSONRPC_VERSION`].
    pub jsonrpc: String,
    /// Absent on a notification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<RequestId>,
    /// Namespaced method name, `<group>.<method>`.
    pub method: String,
    /// Method parameters, when the method takes any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

impl Request {
    /// A request carrying `id`.
    #[must_use]
    pub fn new(id: RequestId, method: impl Into<String>) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id: Some(id),
            method: method.into(),
            params: None,
        }
    }
}

/// One response line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    /// Always [`JSONRPC_VERSION`].
    pub jsonrpc: String,
    /// The request's identifier, `null` when it could not be read.
    pub id: Option<RequestId>,
    /// The result of a successful call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// The failure of a failed call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl Response {
    /// A successful response.
    #[must_use]
    pub fn success(id: Option<RequestId>, result: Value) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// A protocol failure whose JSON-RPC code is derived from its kind.
    ///
    /// The kind and the code are pinned one to one, so callers never pass a code
    /// beside a kind that contradicts it; the human message is the JSON-RPC one
    /// (rewordable) and `detail` is what goes into `error.data.message`.
    #[must_use]
    pub fn protocol_failure(
        id: Option<RequestId>,
        kind: ProtocolKind,
        detail: impl Into<String>,
    ) -> Self {
        Self::failure(
            id,
            kind.code(),
            kind.message(),
            Some(ErrorPayload::new(kind.kind(), detail)),
        )
    }

    /// A failed response, with the structured payload when one is known.
    #[must_use]
    pub fn failure(
        id: Option<RequestId>,
        code: i64,
        message: impl Into<String>,
        data: Option<ErrorPayload>,
    ) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id,
            result: None,
            error: Some(RpcError {
                code,
                message: message.into(),
                data,
            }),
        }
    }
}

/// The `error` member of a failed response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    /// JSON-RPC code, or one of the SDK's own codes.
    pub code: i64,
    /// Human-readable summary, safe to reword.
    pub message: String,
    /// The structured payload callers branch on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<ErrorPayload>,
}

#[cfg(test)]
mod tests {
    use super::{ProtocolKind, Request, RequestId, Response, JSONRPC_VERSION};

    #[test]
    fn request_with_params_round_trips() {
        let request = Request {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id: Some(RequestId::String("abc".to_owned())),
            method: "daemon.status".to_owned(),
            params: Some(serde_json::json!({ "verbose": true })),
        };
        let encoded = serde_json::to_string(&request).expect("a request serializes");
        let decoded: Request = serde_json::from_str(&encoded).expect("a request parses");
        assert_eq!(decoded, request);
    }

    /// A success response carries exactly `jsonrpc`, `id` and `result`; a
    /// protocol failure carries `id` and an `error` whose code follows its kind
    /// and whose `data` holds the structured payload.
    #[test]
    fn response_shapes_are_exact() {
        let success = Response::success(
            Some(RequestId::Number(7)),
            serde_json::json!({"running": true, "pid": 42}),
        );
        let success_json = serde_json::to_string(&success).expect("a response serializes");
        let failure = Response::protocol_failure(
            Some(RequestId::Number(7)),
            ProtocolKind::UNKNOWN_METHOD,
            "unknown method: nope.nope",
        );
        let failure_json = serde_json::to_string(&failure).expect("a response serializes");
        for (case, actual, expected) in [
            (
                "a success response",
                success_json.as_str(),
                concat!(
                    r#"{"jsonrpc":"2.0","id":7,"#,
                    r#""result":{"running":true,"pid":42}}"#
                ),
            ),
            (
                "an error response",
                failure_json.as_str(),
                concat!(
                    r#"{"jsonrpc":"2.0","id":7,"error":{"code":-32601,"#,
                    r#""message":"method not found","#,
                    r#""data":{"kind":"unknown-method","message":"unknown method: nope.nope"}}}"#
                ),
            ),
        ] {
            assert_eq!(actual, expected, "case {case}: the exact JSON on the wire");
        }

        let value: serde_json::Value = serde_json::from_str(&success_json).expect("valid JSON");
        assert_eq!(
            value,
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": 7,
                "result": {"running": true, "pid": 42}
            }),
            "case a success response: exactly jsonrpc, id and result"
        );
    }
}
