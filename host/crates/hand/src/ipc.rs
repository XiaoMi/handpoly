use std::path::PathBuf;

use hand_contracts::{DeviceReadParams, DeviceReadResult, ErrorKind, METHOD_DEVICE_READ};
use hand_daemon::Endpoint;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::client::{self, Answer, TransportFailure};
use crate::daemon;
use crate::error::CliError;

pub(crate) const DAEMON_RESTART_HINT: &str =
    "stop that daemon with `hand daemon stop`, so the next command starts this build's daemon";

/// The hint a command whose daemon ended mid-answer carries: the daemon starts
/// again on the next command.
pub(crate) const LAZY_START_HINT: &str =
    "retry the command; a daemon is started lazily when needed";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallMode {
    Board,
    Local,
}

#[derive(Debug)]
pub(crate) struct ReadFile {
    pub(crate) hw_id: String,
    pub(crate) path: String,
    pub(crate) bytes: Vec<u8>,
}

pub(crate) fn endpoint() -> Result<Endpoint, CliError> {
    let endpoint = Endpoint::resolve()?;
    daemon::ensure_running(&endpoint)?;
    Ok(endpoint)
}

pub(crate) fn call(
    endpoint: &Endpoint,
    method: &str,
    params: Option<Value>,
    mode: CallMode,
) -> Result<Value, CliError> {
    let answer = match mode {
        CallMode::Board => client::call_without_deadline(endpoint, method, params),
        CallMode::Local => client::call_with_params(endpoint, method, params),
    };
    classify_answer(endpoint, method, mode, answer)
}

fn classify_answer(
    endpoint: &Endpoint,
    method: &str,
    mode: CallMode,
    answer: Answer,
) -> Result<Value, CliError> {
    match answer {
        Answer::Result(value) => Ok(value),
        Answer::Daemon(payload)
            if mode == CallMode::Board && payload.kind == ErrorKind::UnknownMethod =>
        {
            Err(CliError::new(
                ErrorKind::IpcUnavailable,
                format!(
                    "the daemon at {} does not implement `{method}`",
                    endpoint.display()
                ),
            )
            .with_hint(DAEMON_RESTART_HINT))
        }
        Answer::Daemon(payload) => Err(CliError::daemon(payload)),
        Answer::NotRunning => Err(CliError::new(
            ErrorKind::IpcUnavailable,
            format!(
                "the daemon at {} stopped before answering `{method}`",
                endpoint.display()
            ),
        )
        .with_hint(LAZY_START_HINT)),
        Answer::Unavailable(failure) => Err(transport_failure(failure, endpoint)),
    }
}

pub(crate) fn decode_value<T: DeserializeOwned>(value: Value, label: &str) -> Result<T, String> {
    serde_json::from_value(value)
        .map_err(|error| format!("the daemon answered a {label} this build cannot read: {error}"))
}

pub(crate) fn decode_answer<T: DeserializeOwned>(value: Value, label: &str) -> Result<T, CliError> {
    decode_value(value, label).map_err(|message| CliError::new(ErrorKind::IpcUnavailable, message))
}

pub(crate) fn read_board_file(device: Option<&str>, path: &str) -> Result<ReadFile, CliError> {
    let endpoint = endpoint()?;
    let params = serde_json::to_value(DeviceReadParams {
        device: device.map(str::to_owned),
        path: path.to_owned(),
    })
    .map_err(|error| CliError::internal(format!("cannot encode the read: {error}")))?;
    let value = call(&endpoint, METHOD_DEVICE_READ, Some(params), CallMode::Board)?;
    let answer: DeviceReadResult = decode_answer(value, "read")?;
    let bytes = answer.data.decode().ok_or_else(|| {
        CliError::new(
            ErrorKind::IpcUnavailable,
            "the daemon answered file data that is not valid base64",
        )
    })?;
    Ok(ReadFile {
        hw_id: answer.hw_id,
        path: answer.path,
        bytes,
    })
}

pub(crate) fn working_directory(context: &str) -> Result<PathBuf, CliError> {
    std::env::current_dir().map_err(|error| {
        CliError::new(
            ErrorKind::ConfigInvalid,
            format!("cannot resolve the working directory the {context} runs from: {error}"),
        )
    })
}

pub(crate) fn transport_failure(failure: TransportFailure, endpoint: &Endpoint) -> CliError {
    let error = CliError::new(ErrorKind::IpcUnavailable, failure.detail);
    match failure.hint {
        Some(hint) => error.with_hint(hint),
        None => error.with_hint(format!("inspect {} and the daemon log", endpoint.display())),
    }
}

#[cfg(test)]
mod tests {
    use hand_contracts::{DeviceList, ErrorKind, ErrorPayload};
    use hand_daemon::Endpoint;
    use serde_json::json;

    use super::{classify_answer, decode_answer, CallMode, DAEMON_RESTART_HINT};
    use crate::client::{Answer, TransportFailure};

    /// Board calls rewrite `unknown-method` to `ipc-unavailable` with the restart
    /// hint, while local calls forward the daemon payload unchanged.
    #[test]
    fn unknown_method_rewrites_only_for_board_calls() {
        let endpoint =
            Endpoint::in_dir(std::env::temp_dir().join("hand-ipc-test")).expect("a valid endpoint");
        let payload = ErrorPayload::new(ErrorKind::UnknownMethod, "unknown method: channel.list");

        let board_error = classify_answer(
            &endpoint,
            "device.read",
            CallMode::Board,
            Answer::Daemon(payload.clone()),
        )
        .expect_err("unknown-method fails");
        assert_eq!(board_error.payload().kind, ErrorKind::IpcUnavailable);
        assert!(board_error
            .payload()
            .message
            .contains("does not implement `device.read`"));
        assert_eq!(
            board_error.payload().hint.as_deref(),
            Some(DAEMON_RESTART_HINT)
        );

        let local_error = classify_answer(
            &endpoint,
            "channel.list",
            CallMode::Local,
            Answer::Daemon(payload),
        )
        .expect_err("unknown-method fails");
        assert_eq!(local_error.payload().kind, ErrorKind::UnknownMethod);
        assert_eq!(
            local_error.payload().message,
            "unknown method: channel.list"
        );
        assert_eq!(local_error.payload().hint, None);
    }

    /// Transport failures and unreadable answers keep `ipc-unavailable` and the
    /// endpoint or shape label.
    #[test]
    fn not_running_unavail_and_decode_failures_keep_ipc_unavailable() {
        let endpoint =
            Endpoint::in_dir(std::env::temp_dir().join("hand-ipc-test")).expect("a valid endpoint");

        let stopped = classify_answer(
            &endpoint,
            "channel.read",
            CallMode::Local,
            Answer::NotRunning,
        )
        .expect_err("not-running fails");
        assert_eq!(stopped.payload().kind, ErrorKind::IpcUnavailable);
        assert!(stopped
            .payload()
            .message
            .contains("stopped before answering `channel.read`"));

        let transport = classify_answer(
            &endpoint,
            "device.read",
            CallMode::Board,
            Answer::Unavailable(TransportFailure {
                detail: "cannot connect".to_owned(),
                hint: Some("check permissions".to_owned()),
            }),
        )
        .expect_err("unavailable fails");
        assert_eq!(transport.payload().kind, ErrorKind::IpcUnavailable);
        assert_eq!(
            transport.payload().hint.as_deref(),
            Some("check permissions")
        );

        let decoded = decode_answer::<DeviceList>(json!({"wrong": true}), "device list")
            .expect_err("wrong shape fails");
        assert_eq!(decoded.payload().kind, ErrorKind::IpcUnavailable);
        assert!(decoded
            .payload()
            .message
            .starts_with("the daemon answered a device list this build cannot read: "));
    }
}
