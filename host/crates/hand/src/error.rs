//! A failure that reached the command layer.
//!
//! Arguments that do not parse are rejected by clap before this type exists
//! (exit `2`); everything after that is one of these, emitted as a single JSON
//! object on stderr with stdout left empty.

use hand_contracts::{ErrorKind, ErrorPayload};
use hand_daemon::EndpointError;

/// An execution failure with a stable kind and a `1` exit status.
#[derive(Debug)]
pub struct CliError {
    payload: ErrorPayload,
}

impl CliError {
    /// A failure of `kind` with `message`.
    #[must_use]
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            payload: ErrorPayload::new(kind, message),
        }
    }

    /// A fault inside this process: the daemon loop it runs, or its own output
    /// plumbing.
    ///
    /// `internal` is reserved for that one meaning (design D6); every condition
    /// the user can act on - an unresolvable state directory, an unusable
    /// endpoint, a spawn that failed - is `ipc-unavailable`.
    #[must_use]
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Internal, message)
    }

    /// The same failure with a suggested next step.
    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.payload.hint = Some(hint.into());
        self
    }

    /// A structured failure the daemon reported; its payload is forwarded as-is.
    #[must_use]
    pub fn daemon(payload: ErrorPayload) -> Self {
        Self { payload }
    }

    /// The payload as it goes to stderr.
    #[must_use]
    pub fn payload(&self) -> &ErrorPayload {
        &self.payload
    }

    /// The process exit status this failure reports.
    #[must_use]
    pub const fn exit_code(&self) -> i32 {
        1
    }

    /// Write the structured error object to stderr.
    pub fn emit(&self) {
        let encoded = serde_json::to_string(self.payload()).unwrap_or_else(|error| {
            format!(r#"{{"kind":"internal","message":"cannot render the error: {error}"}}"#)
        });
        eprintln!("{encoded}");
    }
}

impl From<EndpointError> for CliError {
    fn from(error: EndpointError) -> Self {
        // The payload, not just the message: an endpoint failure can carry the
        // instruction that reaches the state directory it names.
        Self::daemon(error.payload())
    }
}
