use std::path::Path;
use std::time::Duration;

use hand_contracts::{DaemonStatus, ErrorKind, StopResult, METHOD_DAEMON_STOP};
use hand_daemon::{
    claim, lock_path, log_path, serve, Claimed, Diagnostics, Endpoint, STATE_DIR_HINT,
};

use crate::client::{self, Answer, Probe};
use crate::error::CliError;
use crate::ipc;
use crate::{output, spawn};

const STOP_BUDGET: Duration = Duration::from_secs(5);

pub(crate) fn start_detached(json: bool) -> Result<(), CliError> {
    let endpoint = ipc::endpoint()?;
    let status = ensure_running(&endpoint)?;
    output::status(&status, json)
}

pub(crate) fn ensure_running(endpoint: &Endpoint) -> Result<DaemonStatus, CliError> {
    match client::probe(endpoint) {
        Probe::Answered(status) => Ok(status),
        Probe::Unavailable(failure) => Err(ipc::transport_failure(failure, endpoint)),
        Probe::NotRunning => {
            let log = log_path().map_err(|error| {
                CliError::new(ErrorKind::IpcUnavailable, error.to_string())
                    .with_hint(STATE_DIR_HINT)
            })?;
            let lock = lock_path().map_err(|error| {
                CliError::new(ErrorKind::IpcUnavailable, error.to_string())
                    .with_hint(STATE_DIR_HINT)
            })?;
            match spawn::probe_lock(&lock) {
                Ok(spawn::LockProbe::Held) => spawn::wait_for_holder(endpoint, &lock, &log)
                    .map_err(|failure| start_failure(failure, &log, endpoint)),
                Ok(spawn::LockProbe::Free) => spawn_and_wait(endpoint, &log),
                Err(error) => Err(CliError::new(
                    ErrorKind::IpcUnavailable,
                    format!("cannot inspect the daemon lock {}: {error}", lock.display()),
                )
                .with_hint(format!("inspect the daemon log at {}", log.display()))),
            }
        }
    }
}

fn spawn_and_wait(endpoint: &Endpoint, log: &Path) -> Result<DaemonStatus, CliError> {
    let exe = std::env::current_exe().map_err(|error| {
        CliError::new(
            ErrorKind::IpcUnavailable,
            format!("cannot locate the hand binary to spawn a daemon: {error}"),
        )
    })?;
    let mut child = spawn::Spawned::spawn(&exe, log).map_err(|error| {
        CliError::new(
            ErrorKind::IpcUnavailable,
            format!("cannot spawn a daemon for {}: {error}", endpoint.display()),
        )
    })?;
    spawn::wait_ready(endpoint, log, &mut child)
        .map_err(|failure| start_failure(failure, log, endpoint))
}

fn start_failure(failure: spawn::ReadinessFailure, log: &Path, endpoint: &Endpoint) -> CliError {
    CliError::new(ErrorKind::DaemonStartTimeout, failure.detail).with_hint(format!(
        "read the daemon log at {} and retry; the endpoint is {}",
        log.display(),
        endpoint.display()
    ))
}

pub(crate) fn status(json: bool) -> Result<(), CliError> {
    let endpoint = Endpoint::resolve()?;
    match client::probe(&endpoint) {
        Probe::Answered(status) => output::status(&status, json),
        Probe::NotRunning => output::status(&DaemonStatus::not_running(), json),
        Probe::Unavailable(failure) => Err(ipc::transport_failure(failure, &endpoint)),
    }
}

pub(crate) fn stop(json: bool) -> Result<(), CliError> {
    let endpoint = Endpoint::resolve()?;
    match client::call(&endpoint, METHOD_DAEMON_STOP) {
        Answer::Result(value) => {
            let result: StopResult = ipc::decode_answer(value, "stop")?;
            if !client::wait_until_gone(&endpoint, STOP_BUDGET) {
                return Err(CliError::new(
                    ErrorKind::IpcUnavailable,
                    format!(
                        "the daemon at {} still answers after the stop was accepted",
                        endpoint.display()
                    ),
                )
                .with_hint(format!(
                    "inspect {} and the daemon log; the daemon did not shut down",
                    endpoint.display()
                )));
            }
            output::stop(&result, json)
        }
        Answer::NotRunning => Err(CliError::new(
            ErrorKind::DaemonNotRunning,
            format!("no daemon is running at {}", endpoint.display()),
        )
        .with_hint("start one with `hand daemon start`")),
        Answer::Daemon(payload) => Err(CliError::new(
            ErrorKind::IpcUnavailable,
            format!("{}: {}", payload.kind, payload.message),
        )
        .with_hint(format!("inspect {} and the daemon log", endpoint.display()))),
        Answer::Unavailable(failure) => Err(ipc::transport_failure(failure, &endpoint)),
    }
}

pub(crate) fn start_foreground() -> Result<(), CliError> {
    let endpoint = Endpoint::resolve()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| CliError::internal(format!("cannot start the async runtime: {error}")))?;
    let claimed = runtime.block_on(async { claim(&endpoint) })?;
    match claimed {
        Claimed::AlreadyRunning => Err(CliError::new(
            ErrorKind::DaemonAlreadyRunning,
            format!("a daemon already answers {}", endpoint.display()),
        )
        .with_hint(
            "inspect it with `hand daemon status`, or end it with `hand daemon stop` before \
             starting a foreground daemon",
        )),
        Claimed::Acquired(guard) => runtime
            .block_on(serve(guard, Diagnostics::stderr()))
            .map_err(|error| CliError::internal(format!("the daemon failed: {error}"))),
    }
}
