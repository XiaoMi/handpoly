//! `hand call`: call one function a board's plugin script defines.
//!
//! The command owns no port. It makes sure a daemon answers, sends one
//! `device.run` naming the board - when the operator named one - and the function,
//! and lets the daemon resolve the board, resolve the script, deliver it only when
//! it has not already done so, and bound the turn with its own budget. The client
//! sets no deadline: a call queued behind another request for that board waits for
//! it, and only the turn outliving its budget fails as a timeout.
//!
//! The selector is forwarded as the operator spelled it, because resolving it needs
//! the configuration only the daemon holds: the CLI would have to duplicate the
//! alias-first rule and open a window between its own lookup and the call. Which
//! script the function comes from is the daemon's knowledge too: the host file that
//! addresses the board, or the script section of the package it publishes. The
//! daemon also decides whether that script must be delivered again. Every failure
//! keeps the kind the daemon decided, so a missing board, a missing interface, an
//! expired budget and a raised script or function stay apart.

use hand_contracts::{CallArg, DeviceRunParams, DeviceRunResult, ErrorKind, METHOD_DEVICE_RUN};

use crate::error::CliError;
use crate::ipc::{self, CallMode, DAEMON_RESTART_HINT};
use crate::output;

/// `hand call`: call one function on the board the daemon resolves a script for.
///
/// The function name and the positional arguments were already validated and
/// classified by the argument parser; `device` is the selector the operator
/// typed, already screened for emptiness, and `None` when they named no board.
///
/// # Errors
/// A daemon that cannot be reached or started keeps the lifecycle kind that
/// describes it, and a daemon older than `device.run` is `ipc-unavailable` naming
/// the method. A daemon that refuses non-empty `args` as `invalid-request`
/// predates `args`, because this build's own request is valid, and is reported
/// as `ipc-unavailable` naming `device.run` with the restart hint. Every call
/// failure is forwarded with the kind the daemon decided - `channel-not-found`,
/// `channel-attribution-ambiguous`, `channel-offline`, `channel-client-too-slow`
/// or `config-invalid`. stdout stays empty on every failure because rendering
/// happens last.
pub fn run(
    function: &str,
    args: &[CallArg],
    device: Option<&str>,
    json: bool,
) -> Result<(), CliError> {
    let endpoint = ipc::endpoint()?;
    let cwd = ipc::working_directory("call")?.display().to_string();
    let params = serde_json::to_value(DeviceRunParams {
        device: device.map(str::to_owned),
        function: function.to_owned(),
        args: args.to_vec(),
        cwd,
    })
    .map_err(|error| CliError::internal(format!("cannot encode the call: {error}")))?;
    let value = ipc::call(&endpoint, METHOD_DEVICE_RUN, Some(params), CallMode::Board).map_err(
        |error| {
            if error.payload().kind == ErrorKind::InvalidRequest && !args.is_empty() {
                CliError::new(
                    ErrorKind::IpcUnavailable,
                    format!(
                        "the daemon at {} does not support arguments on `{METHOD_DEVICE_RUN}`",
                        endpoint.display()
                    ),
                )
                .with_hint(DAEMON_RESTART_HINT)
            } else {
                error
            }
        },
    )?;
    let answer: DeviceRunResult = ipc::decode_answer(value, "call")?;
    output::call(&answer, json)
}
