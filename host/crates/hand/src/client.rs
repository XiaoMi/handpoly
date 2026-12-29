//! The client half of the IPC contract.
//!
//! Blocking and deliberately thin: connect, write one request line, read one
//! response line, classify. A refused or absent endpoint is an answer
//! ("nothing is running"), not a failure; every other transport problem is
//! `ipc-unavailable`. A daemon that answered with a structured failure keeps its
//! payload, so a command can show the daemon's own kind, message and hint instead
//! of a flattened string.
//!
//! An attachment keeps the same dedicated connection open after its one
//! acknowledgement: [`attach`] returns the acknowledgement plus an
//! [`Attachment`] that yields `channel.data` notifications until the daemon
//! closes the connection or reports a structured failure.
//!
//! A lease is a conversation rather than a subscription, so it has its own
//! long-lived [`LeaseSession`]: the daemon binds a lease to the connection that
//! asked for it, and only that connection may release it again. Every lease call
//! therefore has to travel on one connection that lives as long as the ownership
//! does, which is why leases never use the one-shot helpers above.
//!
//! The transport is a Unix domain socket on Unix and a local named pipe on
//! Windows. Both arrive as a [`Connection`] with the same blocking surface - read,
//! write, timeouts, a duplicated writer and a shutdown that ends the
//! conversation - so nothing above this module knows which platform it is on.

use std::net::Shutdown;
use std::path::Path;
use std::time::{Duration, Instant};

use std::io::{BufRead, BufReader, Write};

use crate::sys::{connect, read_after_disconnect};

use hand_contracts::{
    ChannelAttachAck, ChannelDataParams, ChannelInputRefusedParams, ChannelLeaseParams,
    ChannelLendParams, ChannelLendResult, ChannelReleaseParams, ChannelReleaseResult, DaemonStatus,
    DeviceRunParams, DeviceRunResult, ErrorKind, ErrorPayload, Request, RequestId, Response,
    RpcError, METHOD_CHANNEL_ATTACH, METHOD_CHANNEL_LEND, METHOD_CHANNEL_RELEASE,
    METHOD_DAEMON_STATUS, METHOD_DEVICE_RUN, NOTIFICATION_CHANNEL_DATA,
    NOTIFICATION_CHANNEL_INPUT_REFUSED, NOTIFICATION_CHANNEL_LEASE,
};
use hand_daemon::Endpoint;
use serde_json::Value;

use crate::ipc;

/// Budget for one request/response exchange on an answered endpoint.
const IO_TIMEOUT: Duration = Duration::from_secs(5);

/// The client's side of one IPC connection.
///
/// A Unix domain socket or a named pipe, whichever `crate::sys` selected: both carry
/// the same blocking surface, so nothing above this module knows which platform it is
/// on.
pub use crate::sys::Connection;

/// Connect the way the helpers do, for a test that needs a bare connection.
#[cfg(all(test, windows))]
pub(crate) fn connect_for_test(path: &Path) -> std::io::Result<Connection> {
    connect(path, None)
}

/// A transport failure that stays `ipc-unavailable`, with the hint its cause
/// names when the connect classification knows one.
#[derive(Debug)]
pub struct TransportFailure {
    /// What failed, naming the endpoint or the exchange that failed.
    pub detail: String,
    /// The next step the cause names; `None` keeps the caller's default.
    pub hint: Option<String>,
}

impl TransportFailure {
    /// A failure whose cause names no step beyond the caller's default.
    fn bare(detail: impl Into<String>) -> Self {
        Self {
            detail: detail.into(),
            hint: None,
        }
    }
}

/// What `daemon.status` told us.
#[derive(Debug)]
pub enum Probe {
    /// A daemon answered with its state.
    Answered(DaemonStatus),
    /// Nothing is listening on the endpoint.
    NotRunning,
    /// The endpoint exists but could not be used.
    Unavailable(TransportFailure),
}

/// What one request produced.
#[derive(Debug)]
pub enum Answer {
    /// The daemon answered successfully with this result.
    Result(serde_json::Value),
    /// Nothing is listening on the endpoint.
    NotRunning,
    /// The daemon answered with a structured failure payload.
    Daemon(ErrorPayload),
    /// The endpoint could not be used, the daemon answered a failure with no
    /// structured payload, or it answered a line this build cannot read.
    Unavailable(TransportFailure),
}

/// Ask the endpoint for the daemon's state.
#[must_use]
pub fn probe(endpoint: &Endpoint) -> Probe {
    probe_with_timeout(endpoint, IO_TIMEOUT)
}

/// Ask the endpoint for the daemon's state, giving the exchange `timeout`.
#[must_use]
pub fn probe_with_timeout(endpoint: &Endpoint, timeout: Duration) -> Probe {
    match call_socket(endpoint.socket_path(), METHOD_DAEMON_STATUS, timeout) {
        Answer::Result(value) => match ipc::decode_value::<DaemonStatus>(value, "status") {
            Ok(status) => Probe::Answered(status),
            Err(message) => Probe::Unavailable(TransportFailure::bare(message)),
        },
        Answer::NotRunning => Probe::NotRunning,
        Answer::Daemon(payload) => Probe::Unavailable(TransportFailure::bare(format!(
            "{}: {}",
            payload.kind, payload.message
        ))),
        Answer::Unavailable(failure) => Probe::Unavailable(failure),
    }
}

/// Send one request and classify the outcome.
#[must_use]
pub fn call(endpoint: &Endpoint, method: &str) -> Answer {
    call_socket_with_params(endpoint.socket_path(), method, None, IO_TIMEOUT)
}

/// Send one request with `params` and classify the outcome.
#[must_use]
pub fn call_with_params(endpoint: &Endpoint, method: &str, params: Option<Value>) -> Answer {
    call_socket_with_params(endpoint.socket_path(), method, params, IO_TIMEOUT)
}

/// Send one board command with `params` and wait for its answer with no client
/// deadline.
///
/// A queued or long board command outlives any client clock this process could
/// pick: it may wait behind another request for the same board, whose length is
/// not a function of this command's size. The daemon bounds each board exchange
/// instead; a daemon that dies mid-request closes the socket, which classifies
/// as [`Answer::Unavailable`].
#[must_use]
pub fn call_without_deadline(endpoint: &Endpoint, method: &str, params: Option<Value>) -> Answer {
    call_socket_with_optional_timeout(endpoint.socket_path(), method, params, None)
}

/// Send one request to the daemon listening at `socket` and classify the outcome.
#[must_use]
pub fn call_socket(socket: &Path, method: &str, timeout: Duration) -> Answer {
    call_socket_with_params(socket, method, None, timeout)
}

/// Send one request with `params` to the daemon listening at `socket`.
///
/// The `params` member is omitted when `params` is `None`, matching the wire
/// shape of methods whose parameters are optional.
#[must_use]
pub fn call_socket_with_params(
    socket: &Path,
    method: &str,
    params: Option<Value>,
    timeout: Duration,
) -> Answer {
    call_socket_with_optional_timeout(socket, method, params, Some(timeout))
}

#[derive(Debug)]
struct SplitConnection {
    reader: BufReader<Connection>,
    writer: Connection,
}

enum OpenConnectionError {
    Connect(std::io::Error),
    Setup(TransportFailure),
}

fn open_split_connection(
    socket: &Path,
    connect_budget: Option<Duration>,
    io_timeout: Option<Duration>,
) -> Result<SplitConnection, OpenConnectionError> {
    let endpoint = socket.to_string_lossy();
    let stream = connect(socket, connect_budget).map_err(OpenConnectionError::Connect)?;
    if let Some(timeout) = io_timeout {
        stream.set_read_timeout(Some(timeout)).map_err(|error| {
            OpenConnectionError::Setup(TransportFailure::bare(format!(
                "cannot set a read timeout on {endpoint}: {error}"
            )))
        })?;
        stream.set_write_timeout(Some(timeout)).map_err(|error| {
            OpenConnectionError::Setup(TransportFailure::bare(format!(
                "cannot set a write timeout on {endpoint}: {error}"
            )))
        })?;
    }
    let writer = stream.try_clone().map_err(|error| {
        OpenConnectionError::Setup(TransportFailure::bare(format!(
            "cannot use {endpoint}: {error}"
        )))
    })?;
    Ok(SplitConnection {
        reader: BufReader::new(stream),
        writer,
    })
}

fn encode_request(
    id: i64,
    method: &str,
    params: Option<Value>,
) -> Result<String, serde_json::Error> {
    let mut request = Request::new(RequestId::Number(id), method);
    request.params = params;
    let mut encoded = serde_json::to_string(&request)?;
    encoded.push('\n');
    Ok(encoded)
}

fn write_line(writer: &mut Connection, line: &str) -> std::io::Result<()> {
    writer
        .write_all(line.as_bytes())
        .and_then(|()| writer.flush())
}

enum ReadResponseError {
    Closed,
    Io(std::io::Error),
    Decode(serde_json::Error),
}

fn read_response(reader: &mut BufReader<Connection>) -> Result<Response, ReadResponseError> {
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(0) => Err(ReadResponseError::Closed),
        Ok(_) => serde_json::from_str(&line).map_err(ReadResponseError::Decode),
        Err(error) => Err(ReadResponseError::Io(error)),
    }
}

enum ResponseOutcome {
    Result(Value),
    Error(RpcError),
    Empty,
}

fn split_response(response: Response) -> ResponseOutcome {
    match (response.result, response.error) {
        (Some(result), _) => ResponseOutcome::Result(result),
        (None, Some(error)) => ResponseOutcome::Error(error),
        (None, None) => ResponseOutcome::Empty,
    }
}

fn call_socket_with_optional_timeout(
    socket: &Path,
    method: &str,
    params: Option<Value>,
    timeout: Option<Duration>,
) -> Answer {
    let SplitConnection {
        mut reader,
        mut writer,
    } = match open_split_connection(socket, Some(timeout.unwrap_or(IO_TIMEOUT)), timeout) {
        Ok(connection) => connection,
        Err(OpenConnectionError::Connect(error)) => {
            return classify_connect_error(&socket.to_string_lossy(), &error);
        }
        Err(OpenConnectionError::Setup(failure)) => return Answer::Unavailable(failure),
    };
    let endpoint_display = socket.to_string_lossy().into_owned();
    let encoded = match encode_request(1, method, params) {
        Ok(encoded) => encoded,
        Err(error) => {
            return Answer::Unavailable(TransportFailure::bare(format!(
                "cannot encode a request: {error}"
            )));
        }
    };
    if let Err(error) = write_line(&mut writer, &encoded) {
        return Answer::Unavailable(TransportFailure::bare(format!(
            "cannot send a request to {endpoint_display}: {error}"
        )));
    }
    let response = match read_response(&mut reader) {
        Ok(response) => response,
        Err(ReadResponseError::Closed) => {
            return Answer::Unavailable(TransportFailure::bare(format!(
                "{endpoint_display} closed the connection without answering"
            )));
        }
        Err(ReadResponseError::Io(error)) => {
            return Answer::Unavailable(TransportFailure::bare(format!(
                "no answer from {endpoint_display}: {error}"
            )));
        }
        Err(ReadResponseError::Decode(error)) => {
            return Answer::Unavailable(TransportFailure::bare(format!(
                "{endpoint_display} answered with a line this build cannot read: {error}"
            )));
        }
    };
    match split_response(response) {
        ResponseOutcome::Result(result) => Answer::Result(result),
        ResponseOutcome::Error(error) => match error.data {
            Some(data) => Answer::Daemon(data),
            None => Answer::Unavailable(TransportFailure::bare(error.message)),
        },
        ResponseOutcome::Empty => Answer::Unavailable(TransportFailure::bare(format!(
            "{endpoint_display} answered without a result or an error"
        ))),
    }
}

/// What an attachment request produced before streaming began.
#[derive(Debug)]
pub enum AttachAnswer {
    /// The daemon acknowledged the attachment; `attachment` is ready to read
    /// `channel.data` notifications.
    Attached {
        /// The acknowledged DUT and canonical channel.
        ack: ChannelAttachAck,
        /// The dedicated connection's notification reader.
        attachment: Attachment,
    },
    /// Nothing is listening on the endpoint.
    NotRunning,
    /// The daemon answered with a structured failure payload.
    Daemon(ErrorPayload),
    /// The endpoint could not be used, or it answered a line this build cannot
    /// read.
    Unavailable(TransportFailure),
}

/// One event read from an attachment's dedicated connection.
#[derive(Debug)]
pub enum AttachmentEvent {
    /// The daemon closed the connection without an error.
    Closed,
    /// Captured bytes, in capture order.
    Data(ChannelDataParams),
    /// A lease phase this attachment's own channel reached.
    Lease(ChannelLeaseParams),
    /// The daemon discarded one input because the channel was paused.
    InputRefused(ChannelInputRefusedParams),
    /// The daemon closed this attachment with a structured failure.
    Error(ErrorPayload),
    /// The line was not an attachment notification or a structured error.
    Failure(String),
    /// No notification arrived within the connection's read timeout.
    ///
    /// Reported apart from [`AttachmentEvent::Failure`] because it is not one: the
    /// attachment's caller decides what a silent daemon means, and it is the only
    /// thing that can end a wait the daemon never ends. A timeout that expires inside a
    /// line is a [`AttachmentEvent::Failure`] instead, because there the daemon broke
    /// off a message rather than staying quiet between two.
    TimedOut,
}

/// A dedicated, acknowledged attachment connection.
///
/// Reading is blocking; the caller owns the socket and may clone it for the
/// stdin writer. Dropping or shutting down the attachment closes only this
/// connection.
#[derive(Debug)]
pub struct Attachment {
    reader: BufReader<Connection>,
}

impl Attachment {
    /// A writable clone of the connection for the stdin thread.
    ///
    /// # Errors
    /// Fails when the connection cannot be duplicated or its blocking timeouts
    /// cannot be cleared.
    pub fn writer(&self) -> std::io::Result<Connection> {
        let stream = self.reader.get_ref().try_clone()?;
        stream.set_read_timeout(None)?;
        stream.set_write_timeout(None)?;
        Ok(stream)
    }

    /// Read the next notification or error, blocking until one arrives.
    ///
    /// A read timeout that finds no bytes of a line yet is reported as
    /// [`AttachmentEvent::TimedOut`]: nothing was in progress, so nothing was lost and
    /// the caller decides what a silent daemon means. A timeout that expires after part
    /// of a line has been read is not that bound - the daemon broke off mid-frame - so
    /// the partly read line is dropped and the timeout is reported as
    /// [`AttachmentEvent::Failure`], which the caller reports as `ipc-unavailable`
    /// rather than as a clean end with a dropped notification.
    #[must_use]
    pub fn next(&mut self) -> AttachmentEvent {
        loop {
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Ok(0) => return AttachmentEvent::Closed,
                Ok(_) => {}
                Err(error) => {
                    if read_after_disconnect(self.reader.get_ref()) {
                        return AttachmentEvent::Closed;
                    }
                    if is_read_timeout(&error) {
                        if !line.is_empty() {
                            return AttachmentEvent::Failure(format!(
                                "the daemon broke off an attachment notification after {} bytes: {error}",
                                line.len()
                            ));
                        }
                        return AttachmentEvent::TimedOut;
                    }
                    return AttachmentEvent::Failure(format!(
                        "cannot read an attachment notification: {error}"
                    ));
                }
            }
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            return decode_attachment_line(line);
        }
    }

    /// Give each read `timeout`, or clear the bound with `None`.
    ///
    /// [`Attachment::writer`] clears the read timeout so that a quiet attachment does
    /// not look like a failure; the caller that owns the reading side arms its own
    /// bound through here afterwards.
    ///
    /// # Errors
    /// Fails when the connection cannot take a read timeout.
    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()> {
        self.reader.get_ref().set_read_timeout(timeout)
    }

    /// Close both directions of the dedicated connection.
    pub fn close(&self) {
        let _ = self.reader.get_ref().shutdown(Shutdown::Both);
    }
}

/// Send `channel.attach` with already encoded `params` and wait for its
/// acknowledgement.
///
/// `params` is a JSON object because the attach tail keeps the CLI's spelling
/// rather than a normalized byte count; the daemon validates it. The returned
/// [`Attachment`] shares no writer state with this function, so the caller can
/// split reading and stdin writing as soon as the acknowledgement arrives. The
/// handshake keeps the ordinary request timeout; once attached, the stream is
/// deliberately unbounded.
#[must_use]
pub fn attach(endpoint: &Endpoint, params: Value) -> AttachAnswer {
    let socket = endpoint.socket_path();
    let endpoint_display = socket.to_string_lossy().into_owned();
    let encoded = match encode_request(1, METHOD_CHANNEL_ATTACH, Some(params)) {
        Ok(encoded) => encoded,
        Err(error) => {
            return AttachAnswer::Unavailable(TransportFailure::bare(format!(
                "cannot encode an attach request: {error}"
            )));
        }
    };
    let SplitConnection {
        mut reader,
        mut writer,
    } = match open_split_connection(socket, Some(IO_TIMEOUT), Some(IO_TIMEOUT)) {
        Ok(connection) => connection,
        Err(OpenConnectionError::Connect(error)) => {
            return match classify_connect_error(&endpoint_display, &error) {
                Answer::NotRunning => AttachAnswer::NotRunning,
                Answer::Unavailable(failure) => AttachAnswer::Unavailable(failure),
                Answer::Result(_) | Answer::Daemon(_) => {
                    AttachAnswer::Unavailable(TransportFailure::bare(error.to_string()))
                }
            };
        }
        Err(OpenConnectionError::Setup(failure)) => return AttachAnswer::Unavailable(failure),
    };
    if let Err(error) = write_line(&mut writer, &encoded) {
        return AttachAnswer::Unavailable(TransportFailure::bare(format!(
            "cannot send an attach request to {endpoint_display}: {error}"
        )));
    }
    let response = match read_response(&mut reader) {
        Ok(response) => response,
        Err(ReadResponseError::Closed) => {
            return AttachAnswer::Unavailable(TransportFailure::bare(format!(
                "{endpoint_display} closed the connection without acknowledging an attachment"
            )));
        }
        Err(ReadResponseError::Io(error)) => {
            return AttachAnswer::Unavailable(TransportFailure::bare(format!(
                "no attach answer from {endpoint_display}: {error}"
            )));
        }
        Err(ReadResponseError::Decode(error)) => {
            return AttachAnswer::Unavailable(TransportFailure::bare(format!(
                "{endpoint_display} answered with a line this build cannot read: {error}"
            )));
        }
    };
    match split_response(response) {
        ResponseOutcome::Result(value) => match serde_json::from_value::<ChannelAttachAck>(value) {
            Ok(ack) => {
                if let Err(error) = reader.get_ref().set_read_timeout(None) {
                    return AttachAnswer::Unavailable(TransportFailure::bare(format!(
                        "cannot clear the read timeout on {endpoint_display}: {error}"
                    )));
                }
                if let Err(error) = reader.get_ref().set_write_timeout(None) {
                    return AttachAnswer::Unavailable(TransportFailure::bare(format!(
                        "cannot clear the write timeout on {endpoint_display}: {error}"
                    )));
                }
                AttachAnswer::Attached {
                    ack,
                    attachment: Attachment { reader },
                }
            }
            Err(error) => AttachAnswer::Unavailable(TransportFailure::bare(format!(
                "{endpoint_display} answered an attach acknowledgement this build cannot read: {error}"
            ))),
        },
        ResponseOutcome::Error(error) => match error.data {
            Some(data) => AttachAnswer::Daemon(data),
            None => AttachAnswer::Unavailable(TransportFailure::bare(error.message)),
        },
        ResponseOutcome::Empty => AttachAnswer::Unavailable(TransportFailure::bare(format!(
            "{endpoint_display} answered an attach without a result or an error"
        ))),
    }
}

/// Decode one line read after the attach acknowledgement.
///
/// Only the three documented notifications are accepted: `channel.data` carries
/// captured bytes, `channel.lease` a lifecycle phase, and
/// `channel.inputRefused` the news that typed input was discarded. Every other
/// method is a failure rather than a skipped line, so a daemon that speaks a
/// shape this build cannot read is never silently ignored.
fn decode_attachment_line(line: &str) -> AttachmentEvent {
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => {
            return AttachmentEvent::Failure(format!(
                "the daemon sent an attachment line this build cannot read: {error}"
            ));
        }
    };
    if let Some(error) = value.get("error") {
        let error = match serde_json::from_value::<RpcError>(error.clone()) {
            Ok(error) => error,
            Err(error) => {
                return AttachmentEvent::Failure(format!(
                    "the daemon sent an attachment error this build cannot read: {error}"
                ));
            }
        };
        return match error.data {
            Some(data) => AttachmentEvent::Error(data),
            None => match ErrorKind::from_rpc_code(error.code) {
                Some(kind) => AttachmentEvent::Error(ErrorPayload::new(kind, error.message)),
                None => AttachmentEvent::Failure(error.message),
            },
        };
    }
    if let Some(method) = value.get("method").and_then(Value::as_str) {
        let params = match value.get("params").cloned() {
            Some(params) => params,
            None => {
                return AttachmentEvent::Failure(format!(
                    "the daemon sent `{method}` without parameters"
                ));
            }
        };
        return match method {
            NOTIFICATION_CHANNEL_DATA => {
                match serde_json::from_value::<ChannelDataParams>(params) {
                    Ok(params) => AttachmentEvent::Data(params),
                    Err(error) => AttachmentEvent::Failure(format!(
                        "the daemon sent channel data this build cannot read: {error}"
                    )),
                }
            }
            NOTIFICATION_CHANNEL_LEASE => {
                match serde_json::from_value::<ChannelLeaseParams>(params) {
                    Ok(params) => AttachmentEvent::Lease(params),
                    Err(error) => AttachmentEvent::Failure(format!(
                        "the daemon sent a lease notice this build cannot read: {error}"
                    )),
                }
            }
            NOTIFICATION_CHANNEL_INPUT_REFUSED => {
                match serde_json::from_value::<ChannelInputRefusedParams>(params) {
                    Ok(params) => AttachmentEvent::InputRefused(params),
                    Err(error) => AttachmentEvent::Failure(format!(
                        "the daemon sent an input refusal this build cannot read: {error}"
                    )),
                }
            }
            other => AttachmentEvent::Failure(format!(
                "the daemon sent unexpected attachment notification `{other}`"
            )),
        };
    }
    if value.get("result").is_some() {
        return AttachmentEvent::Failure(
            "the daemon answered a result on an attachment connection".to_owned(),
        );
    }
    AttachmentEvent::Failure(
        "the daemon sent neither an attachment notification nor a structured error".to_owned(),
    )
}

/// Whether `error` is an expired read timeout rather than a failed connection.
///
/// A socket reports an expired `SO_RCVTIMEO` as `WouldBlock` on some hosts and as
/// `TimedOut` on others; the Windows pipe wrapper only ever says `TimedOut`.
fn is_read_timeout(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
    )
}

/// What a [`LeaseSession`] produced instead of a lease result.
///
/// A [`LeaseFailure::Daemon`] answer leaves the session usable: the daemon
/// refused the request, and the connection that owns an earlier lease is still
/// exactly the connection it was. Every other failure ends the session, because
/// only a new connection can say who it is again; the failure that ended it is
/// reported once and [`LeaseFailure::Finished`] covers every later call. The one
/// exception is parameters this build could not encode: they are reported without
/// anything reaching the wire, so the session is unchanged and the next call is
/// still this owner's. Encoding a whole [`Request`] happens after its id was
/// taken, so that local failure does end the session like every other one.
///
#[derive(Debug)]
pub enum LeaseFailure {
    /// Nothing is listening on the endpoint.
    NotRunning,
    /// The daemon answered with its structured failure payload, for example a
    /// `channel-lent` conflict or a refused channel group.
    Daemon(ErrorPayload),
    /// The last exchange failed locally: the connection could not be used, the
    /// daemon closed it, or it answered something this build cannot attribute.
    /// An error answer without the structured payload that every answer of this
    /// daemon carries belongs here too, because an out-of-contract answer cannot
    /// be matched to this request: whatever the daemon did with it is unknown.
    Unavailable(TransportFailure),
    /// An earlier failure already ended this session. Opening another one is the
    /// caller's decision, because a new connection is a new owner to the daemon,
    /// not a continuation of this one.
    Finished,
}

#[derive(Clone, Copy)]
enum ReadBudget {
    Session,
    Unbounded,
}

/// A long-lived lease connection.
///
/// A lease belongs to the IPC connection that asked for it: `channel.release`
/// requires that same connection, and the daemon releases everything it lent
/// when the connection ends. This type is that connection - one socket, one
/// writer, one buffered reader and monotonically increasing request ids - so an
/// owner established by [`LeaseSession::lend`] survives every later call made on
/// the session.
///
/// It deliberately offers no streaming (a lease is a conversation, not a
/// subscription), no implicit retry, and no reconnect. A retried `channel.lend`
/// is a second acquisition, not a repeat of the first, and a reconnected socket
/// is a different owner to the daemon; both are decisions the caller has to make
/// on purpose. Dropping the session closes the connection, which is what makes
/// the daemon release the leases it lent to it.
#[derive(Debug)]
pub struct LeaseSession {
    connection: SplitConnection,
    endpoint: String,
    timeout: Duration,
    next_id: i64,
    finished: bool,
}

impl LeaseSession {
    /// Open a lease session on `endpoint`.
    ///
    /// [`LeaseSession::lend`] and [`LeaseSession::release`] keep [`IO_TIMEOUT`],
    /// while [`LeaseSession::run`] imposes no client deadline; nothing expires a
    /// lease on the daemon side.
    ///
    /// # Errors
    /// Fails with [`LeaseFailure::NotRunning`] when nothing is listening, and
    /// with [`LeaseFailure::Unavailable`] when the endpoint exists but cannot be
    /// used.
    pub fn connect(endpoint: &Endpoint) -> Result<Self, LeaseFailure> {
        Self::connect_socket(endpoint.socket_path(), IO_TIMEOUT)
    }

    /// Open a lease session on the daemon listening at `socket`.
    ///
    /// # Errors
    /// As [`LeaseSession::connect`].
    pub fn connect_socket(socket: &Path, timeout: Duration) -> Result<Self, LeaseFailure> {
        let endpoint = socket.to_string_lossy().into_owned();
        let connection = match open_split_connection(socket, Some(timeout), Some(timeout)) {
            Ok(connection) => connection,
            Err(OpenConnectionError::Connect(error)) => {
                return Err(lease_connect_error(&endpoint, &error));
            }
            Err(OpenConnectionError::Setup(failure)) => {
                return Err(LeaseFailure::Unavailable(failure));
            }
        };
        Ok(Self {
            connection,
            endpoint,
            timeout,
            next_id: 1,
            finished: false,
        })
    }

    /// Ask the daemon to lend this connection the channels in `params`.
    ///
    /// # Errors
    /// Fails with [`LeaseFailure::Daemon`] when the daemon refuses the request
    /// (for example `channel-lent`), and ends the session when the answer is lost
    /// or unreadable: a lend whose outcome is unknown may have committed a lease
    /// this session could never release by name.
    pub fn lend(&mut self, params: &ChannelLendParams) -> Result<ChannelLendResult, LeaseFailure> {
        let params = match serde_json::to_value(params) {
            Ok(params) => params,
            Err(error) => {
                // Nothing reached the wire, so this is the one local failure that
                // leaves the session as it was.
                return Err(LeaseFailure::Unavailable(TransportFailure::bare(format!(
                    "cannot encode `{METHOD_CHANNEL_LEND}` parameters: {error}"
                ))));
            }
        };
        match self.exchange(METHOD_CHANNEL_LEND, Some(params), ReadBudget::Session) {
            Ok(value) => match serde_json::from_value::<ChannelLendResult>(value) {
                Ok(result) => Ok(result),
                Err(error) => Err(self.stop(format!(
                    "{} answered a `{METHOD_CHANNEL_LEND}` result this build cannot read: {error}",
                    self.endpoint
                ))),
            },
            Err(failure) => Err(failure),
        }
    }

    /// Call `function` on `hw_id` over this lease's connection.
    ///
    /// A download's hooks name a function of the script the lease resolved, and
    /// they run on the board that lease names. Sending them on this connection
    /// keeps the whole run one owner to the daemon: a hook cannot be served from
    /// a second connection while the lease is still held here.
    ///
    /// # Errors
    /// As [`LeaseSession::lend`]: the daemon's own payload when the call fails,
    /// and an ended session when the answer is lost, because a call whose outcome
    /// is unknown cannot be retried on a connection that no longer owns the
    /// lease.
    pub fn run(
        &mut self,
        hw_id: &str,
        function: &str,
        cwd: &str,
    ) -> Result<DeviceRunResult, LeaseFailure> {
        let params = DeviceRunParams {
            device: Some(hw_id.to_owned()),
            function: function.to_owned(),
            args: Vec::new(),
            cwd: cwd.to_owned(),
        };
        let params = match serde_json::to_value(params) {
            Ok(params) => params,
            Err(error) => {
                return Err(LeaseFailure::Unavailable(TransportFailure::bare(format!(
                    "cannot encode `{METHOD_DEVICE_RUN}` parameters: {error}"
                ))))
            }
        };
        match self.exchange(METHOD_DEVICE_RUN, Some(params), ReadBudget::Unbounded) {
            Ok(value) => match serde_json::from_value::<DeviceRunResult>(value) {
                Ok(result) => Ok(result),
                Err(error) => Err(self.stop(format!(
                    "{} answered a `{METHOD_DEVICE_RUN}` result this build cannot read: {error}",
                    self.endpoint
                ))),
            },
            Err(failure) => Err(failure),
        }
    }

    /// Give `lease` back to the daemon.
    ///
    /// # Errors
    /// As [`LeaseSession::lend`]. Releasing a token this owner has already
    /// released repeats the first result, because that is the daemon's
    /// idempotence and not something this session has to arrange.
    pub fn release(&mut self, lease: &str) -> Result<ChannelReleaseResult, LeaseFailure> {
        let params = ChannelReleaseParams {
            lease: lease.to_owned(),
        };
        let params = match serde_json::to_value(&params) {
            Ok(params) => params,
            Err(error) => {
                return Err(LeaseFailure::Unavailable(TransportFailure::bare(format!(
                    "cannot encode `{METHOD_CHANNEL_RELEASE}` parameters: {error}"
                ))));
            }
        };
        match self.exchange(METHOD_CHANNEL_RELEASE, Some(params), ReadBudget::Session) {
            Ok(value) => match serde_json::from_value::<ChannelReleaseResult>(value) {
                Ok(result) => Ok(result),
                Err(error) => Err(self.stop(format!(
                    "{} answered a `{METHOD_CHANNEL_RELEASE}` result this build cannot read: {error}",
                    self.endpoint
                ))),
            },
            Err(failure) => Err(failure),
        }
    }

    fn exchange(
        &mut self,
        method: &str,
        params: Option<Value>,
        read_budget: ReadBudget,
    ) -> Result<Value, LeaseFailure> {
        if self.finished {
            return Err(LeaseFailure::Finished);
        }
        let id = self.next_id;
        self.next_id += 1;
        let encoded = match encode_request(id, method, params) {
            Ok(encoded) => encoded,
            Err(error) => {
                return Err(self.stop(format!("cannot encode a `{method}` request: {error}")));
            }
        };
        if let Err(error) = write_line(&mut self.connection.writer, &encoded) {
            return Err(self.stop(format!(
                "cannot send a `{method}` request to {}: {error}",
                self.endpoint
            )));
        }
        if matches!(read_budget, ReadBudget::Unbounded) {
            if let Err(error) = self.connection.reader.get_ref().set_read_timeout(None) {
                return Err(self.stop(format!(
                    "cannot clear the read timeout on {}: {error}",
                    self.endpoint
                )));
            }
        }
        let response = read_response(&mut self.connection.reader);
        if matches!(read_budget, ReadBudget::Unbounded) {
            if let Err(error) = self
                .connection
                .reader
                .get_ref()
                .set_read_timeout(Some(self.timeout))
            {
                return Err(self.stop(format!(
                    "cannot restore the read timeout on {}: {error}",
                    self.endpoint
                )));
            }
        }
        let response = match response {
            Ok(response) => response,
            Err(ReadResponseError::Closed) => {
                return Err(self.stop(format!(
                    "{} closed the connection without answering `{method}`",
                    self.endpoint
                )));
            }
            Err(ReadResponseError::Io(error)) => {
                return Err(self.stop(format!(
                    "no `{method}` answer from {}: {error}",
                    self.endpoint
                )));
            }
            Err(ReadResponseError::Decode(error)) => {
                return Err(self.stop(format!(
                    "{} answered a line this build cannot read: {error}",
                    self.endpoint
                )));
            }
        };
        if response.id != Some(RequestId::Number(id)) {
            return Err(self.stop(format!(
                "{} answered request {:?}, expected {id}",
                self.endpoint, response.id
            )));
        }
        match split_response(response) {
            ResponseOutcome::Result(result) => Ok(result),
            ResponseOutcome::Error(error) => Err(match error.data {
                Some(data) => LeaseFailure::Daemon(data),
                None => self.stop(format!(
                    "{} answered `{method}` with an error this build cannot attribute: {}",
                    self.endpoint, error.message
                )),
            }),
            ResponseOutcome::Empty => Err(self.stop(format!(
                "{} answered `{method}` without a result or an error",
                self.endpoint
            ))),
        }
    }

    /// Give up the connection and report `detail`.
    ///
    /// A session that lost track of its own answer cannot know which owner it
    /// still is, so it also stops looking like one: shutting the socket down
    /// hands the daemon the EOF that releases whatever it lent to it.
    fn stop(&mut self, detail: String) -> LeaseFailure {
        self.finished = true;
        let _ = self.connection.writer.shutdown(Shutdown::Both);
        LeaseFailure::Unavailable(TransportFailure::bare(detail))
    }
}

impl Drop for LeaseSession {
    /// Close the connection, which is how the daemon learns this owner is gone.
    ///
    /// The shutdown is explicit rather than left to the file descriptors, so the
    /// owner's leases are released when this value dies and not whenever the last
    /// duplicate of the socket happens to be dropped.
    fn drop(&mut self) {
        let _ = self.connection.writer.shutdown(Shutdown::Both);
    }
}

fn lease_connect_error(endpoint: &str, error: &std::io::Error) -> LeaseFailure {
    match classify_connect_error(endpoint, error) {
        Answer::NotRunning => LeaseFailure::NotRunning,
        Answer::Unavailable(failure) => LeaseFailure::Unavailable(failure),
        Answer::Result(_) | Answer::Daemon(_) => {
            LeaseFailure::Unavailable(TransportFailure::bare(error.to_string()))
        }
    }
}

/// Wait until the endpoint stops accepting connections, within `budget`.
///
/// Returns whether the endpoint is gone.
#[must_use]
pub fn wait_until_gone(endpoint: &Endpoint, budget: Duration) -> bool {
    let deadline = Instant::now() + budget;
    loop {
        match connect(endpoint.socket_path(), None) {
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                ) =>
            {
                return true;
            }
            _ => {}
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The detail a failed connect reports: the endpoint and the platform's error.
fn connect_detail(endpoint: &str, error: &std::io::Error) -> String {
    format!("cannot connect to {endpoint}: {error}")
}

/// The hint a connect the platform refused as not permitted carries.
const CROSS_USER_HINT: &str = "the daemon was started by another user";

/// Classify a failed connect: an absent or refusing endpoint is no daemon; a
/// denied one is `ipc-unavailable` with the hint its cause names; every other
/// failure is `ipc-unavailable` without a hint of its own.
fn classify_connect_error(endpoint: &str, error: &std::io::Error) -> Answer {
    match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => Answer::NotRunning,
        std::io::ErrorKind::PermissionDenied => {
            Answer::Unavailable(denied_connect(endpoint, error))
        }
        _ => Answer::Unavailable(TransportFailure::bare(connect_detail(endpoint, error))),
    }
}

#[cfg(unix)]
const EPERM: i32 = 1;

#[cfg(unix)]
fn denied_connect(endpoint: &str, error: &std::io::Error) -> TransportFailure {
    let hint = if error.raw_os_error() == Some(EPERM) {
        "this environment forbids Unix sockets; the daemon has to be reached from outside it"
    } else {
        CROSS_USER_HINT
    };
    TransportFailure {
        detail: connect_detail(endpoint, error),
        hint: Some(hint.to_owned()),
    }
}

#[cfg(not(unix))]
fn denied_connect(endpoint: &str, error: &std::io::Error) -> TransportFailure {
    TransportFailure {
        detail: connect_detail(endpoint, error),
        hint: Some(CROSS_USER_HINT.to_owned()),
    }
}

/// One attachment line decoded to the phase it names.
#[cfg(test)]
mod decoder_tests {
    use crate::test_support::SERIAL0;
    use hand_contracts::ChannelLeasePhase;

    use super::{decode_attachment_line, AttachmentEvent};

    /// Every lifecycle phase decodes to its typed form, with the members the
    /// phase carries and nothing else.
    #[test]
    fn lease_notices_decode_to_their_phase() {
        let cases = [
            (
                concat!(
                    r#"{"jsonrpc":"2.0","method":"channel.lease","params":"#,
                    r#"{"dut":"front-lock","channel":"serial:0","phase":"lent","holder":"download"}}"#
                ),
                ChannelLeasePhase::Lent {
                    holder: "download".to_owned(),
                },
            ),
            (
                concat!(
                    r#"{"jsonrpc":"2.0","method":"channel.lease","params":"#,
                    r#"{"dut":"front-lock","channel":"serial:0","phase":"released"}}"#
                ),
                ChannelLeasePhase::Released,
            ),
            (
                concat!(
                    r#"{"jsonrpc":"2.0","method":"channel.lease","params":"#,
                    r#"{"dut":"front-lock","channel":"serial:0","phase":"resumed"}}"#
                ),
                ChannelLeasePhase::Resumed,
            ),
        ];
        for (line, phase) in cases {
            match decode_attachment_line(line) {
                AttachmentEvent::Lease(params) => {
                    assert_eq!(params.dut, "front-lock", "{phase:?}: dut");
                    assert_eq!(params.channel, SERIAL0, "{phase:?}");
                    assert_eq!(params.phase, phase, "the phase is typed, not a string");
                }
                other => panic!("expected the lease notice {phase:?}, received {other:?}"),
            }
        }
    }

    /// A refusal names the attachment whose input was discarded, with no error
    /// kind or message to mistake for a failure.
    #[test]
    fn input_refusals_decode_to_the_attachment_they_name() {
        let line = concat!(
            r#"{"jsonrpc":"2.0","method":"channel.inputRefused","params":"#,
            r#"{"dut":"front-lock","channel":"serial:0"}}"#
        );
        match decode_attachment_line(line) {
            AttachmentEvent::InputRefused(params) => {
                assert_eq!(params.dut, "front-lock");
                assert_eq!(params.channel, SERIAL0);
            }
            other => panic!("expected an input refusal, received {other:?}"),
        }
    }

    /// A malformed, unknown or unexpected line fails explicitly rather than being
    /// skipped, ignored or misread as data.
    #[test]
    fn unexpected_attachment_lines_are_failures() {
        let cases = [
            (
                "an unknown phase",
                r#"{"jsonrpc":"2.0","method":"channel.lease","params":{"dut":"front-lock","channel":"serial:0","phase":"paused"}}"#,
            ),
            (
                "a lent notice without a holder",
                r#"{"jsonrpc":"2.0","method":"channel.lease","params":{"dut":"front-lock","channel":"serial:0","phase":"lent"}}"#,
            ),
            (
                "a released notice with a holder",
                r#"{"jsonrpc":"2.0","method":"channel.lease","params":{"dut":"front-lock","channel":"serial:0","phase":"released","holder":"download"}}"#,
            ),
            (
                "a lease notice without parameters",
                r#"{"jsonrpc":"2.0","method":"channel.lease"}"#,
            ),
            (
                "a refusal without parameters",
                r#"{"jsonrpc":"2.0","method":"channel.inputRefused"}"#,
            ),
            (
                "a refusal without a channel",
                r#"{"jsonrpc":"2.0","method":"channel.inputRefused","params":{"dut":"front-lock"}}"#,
            ),
            (
                "a refusal carrying an error kind",
                concat!(
                    r#"{"jsonrpc":"2.0","method":"channel.inputRefused","params":"#,
                    r#"{"dut":"front-lock","channel":"serial:0","kind":"channel-lent"}}"#
                ),
            ),
            (
                "an unknown notification",
                r#"{"jsonrpc":"2.0","method":"channel.other","params":{}}"#,
            ),
            (
                "data without parameters",
                r#"{"jsonrpc":"2.0","method":"channel.data"}"#,
            ),
            (
                "a result on an attachment connection",
                r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
            ),
            ("a line that is not JSON", "not json"),
            ("an envelope with neither", r#"{"jsonrpc":"2.0"}"#),
        ];
        for (case, line) in cases {
            match decode_attachment_line(line) {
                AttachmentEvent::Failure(detail) => {
                    assert!(!detail.is_empty(), "{case}: the failure explains itself");
                }
                other => panic!("{case}: expected a failure, received {other:?}"),
            }
        }
    }
}

// The client's unit tests drive stand-in Unix sockets, which is the transport
// the helpers abstract over on this host.
#[cfg(all(test, unix))]
mod tests {
    use std::collections::VecDeque;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use crate::test_support::{SERIAL0, SERIAL1};
    use hand_contracts::{
        CallSource, ChannelEntryFile, ChannelLeasePort, ChannelLendParams, ChannelLendResult,
        ChannelReleaseResult, DeviceRunResult, Download, ErrorKind, ErrorPayload, LendDocument,
        Request, RequestId, Response, Target, DOMAIN_ERROR, METHOD_CHANNEL_LEND,
        METHOD_CHANNEL_RELEASE, METHOD_DEVICE_RUN,
    };
    use serde_json::{json, Value};

    use super::{
        call_socket, call_socket_with_params, Answer, LeaseFailure, LeaseSession, IO_TIMEOUT,
    };

    /// A one-connection endpoint that writes `answer` once and closes.
    struct StandIn {
        socket: PathBuf,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl StandIn {
        fn new(name: &str, answer: &str) -> Self {
            let socket = std::env::temp_dir().join(format!(
                "hand-client-test-{}-{name}.sock",
                std::process::id()
            ));
            let _ = std::fs::remove_file(&socket);
            let listener = UnixListener::bind(&socket).expect("a listening socket");
            listener
                .set_nonblocking(true)
                .expect("a non-blocking listener");
            let answer = answer.to_owned();
            let handle = thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(10);
                loop {
                    match listener.accept() {
                        Ok((stream, _peer)) => {
                            stream
                                .set_nonblocking(false)
                                .expect("a blocking accepted connection");
                            let mut reader =
                                BufReader::new(stream.try_clone().expect("a cloned stream"));
                            let mut line = String::new();
                            let _ = reader.read_line(&mut line);
                            let mut writer = stream;
                            let _ = writer.write_all(answer.as_bytes());
                            let _ = writer.flush();
                            return;
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            if Instant::now() >= deadline {
                                return;
                            }
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => return,
                    }
                }
            });
            Self {
                socket,
                handle: Some(handle),
            }
        }
    }

    impl Drop for StandIn {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.socket);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    /// A daemon domain error arrives as its payload: kind, message and hint are
    /// not flattened on the way.
    fn daemon_error_preservation_keeps_kind_message_and_hint(case: &str) {
        let stand_in = StandIn::new(
            "structured",
            concat!(
                r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"#,
                r#""message":"invalid identity configuration","#,
                r#""data":{"kind":"config-invalid","#,
                r#""message":"duplicate hw_id in a.json and b.json","#,
                r#""hint":"edit one of the two files"}}}"#,
                "\n"
            ),
        );
        let answer = call_socket(
            &stand_in.socket,
            hand_contracts::METHOD_DEVICE_LIST,
            Duration::from_secs(5),
        );
        match answer {
            Answer::Daemon(payload) => assert_eq!(
                payload,
                ErrorPayload::new(
                    ErrorKind::ConfigInvalid,
                    "duplicate hw_id in a.json and b.json"
                )
                .with_hint("edit one of the two files"),
                "{case}: kind, message and hint survive"
            ),
            other => panic!("{case}: expected the daemon payload, got {other:?}"),
        }
    }

    /// A line this build cannot decode is a local failure, not a daemon payload.
    fn daemon_error_preservation_leaves_a_decode_failure_local(case: &str) {
        let stand_in = StandIn::new("garbage", "this is not a response\n");
        let answer = call_socket(
            &stand_in.socket,
            hand_contracts::METHOD_DEVICE_LIST,
            Duration::from_secs(5),
        );
        match answer {
            Answer::Unavailable(failure) => assert!(
                failure.detail.contains("cannot read"),
                "{case}: the local failure names the decode problem: {}",
                failure.detail
            ),
            other => panic!("{case}: expected a local failure, got {other:?}"),
        }
    }

    /// An error response without `data` keeps the old flattened-message path.
    fn daemon_error_preservation_without_data_stays_unstructured(case: &str) {
        let stand_in = StandIn::new(
            "no-data",
            concat!(
                r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32603,"#,
                r#""message":"internal error"}}"#,
                "\n"
            ),
        );
        match call_socket(
            &stand_in.socket,
            hand_contracts::METHOD_DEVICE_LIST,
            Duration::from_secs(5),
        ) {
            Answer::Unavailable(failure) => {
                assert_eq!(
                    failure.detail, "internal error",
                    "{case}: the flattened message"
                )
            }
            other => panic!("{case}: expected the flattened message, got {other:?}"),
        }
    }

    /// One scripted answer for one lease request.
    enum Reply {
        /// A success response carrying `result`.
        Result(Value),
        /// A success response after waiting `delay`.
        Delayed(Duration, Value),
        /// A domain failure carrying `payload`.
        Failure(ErrorPayload),
        /// A success response for a request the session never sent.
        WrongId(Value),
        /// A line that is not a response.
        Garbage,
        /// An error answer without `error.data`.
        BareError,
        /// Close the connection without answering.
        Close,
    }

    /// What the scripted daemon saw.
    #[derive(Debug, Default)]
    struct Recorded {
        connections: usize,
        requests: Vec<Request>,
        answered: usize,
        eofs: usize,
    }

    /// A scripted lease daemon on a real Unix socket.
    ///
    /// The listener outlives every connection, so a session that reconnected
    /// would appear as a second `connections`; and the handler keeps reading
    /// after each answer, so a session that stayed connected shows up as exactly
    /// one. Declare it before the session in a test: the session then drops (and
    /// so closes) first, and the handler is never left waiting on a live peer.
    struct LeaseStandIn {
        socket: PathBuf,
        state: Arc<Mutex<Recorded>>,
        stop: Arc<AtomicBool>,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl LeaseStandIn {
        fn new(name: &str, replies: Vec<Reply>) -> Self {
            let socket = std::env::temp_dir().join(format!(
                "hand-lease-test-{}-{name}.sock",
                std::process::id()
            ));
            let _ = std::fs::remove_file(&socket);
            let listener = UnixListener::bind(&socket).expect("a listening socket");
            listener
                .set_nonblocking(true)
                .expect("a non-blocking listener");
            let state = Arc::new(Mutex::new(Recorded::default()));
            let stop = Arc::new(AtomicBool::new(false));
            let handle = {
                let state = Arc::clone(&state);
                let stop = Arc::clone(&stop);
                thread::spawn(move || {
                    let mut replies: VecDeque<Reply> = replies.into();
                    let deadline = Instant::now() + Duration::from_secs(10);
                    loop {
                        if stop.load(Ordering::SeqCst) || Instant::now() >= deadline {
                            return;
                        }
                        match listener.accept() {
                            Ok((stream, _peer)) => {
                                stream
                                    .set_nonblocking(false)
                                    .expect("a blocking accepted connection");
                                state.lock().expect("the record").connections += 1;
                                serve_connection(&stream, &state, &mut replies, &stop);
                            }
                            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                                thread::sleep(Duration::from_millis(2));
                            }
                            Err(_) => return,
                        }
                    }
                })
            };
            Self {
                socket,
                state,
                stop,
                handle: Some(handle),
            }
        }

        fn connections(&self) -> usize {
            self.state.lock().expect("the record").connections
        }

        fn requests(&self) -> Vec<Request> {
            self.state.lock().expect("the record").requests.clone()
        }

        /// Wait, briefly, until `done` holds for the recorded traffic.
        fn wait_for(&self, what: &str, done: impl Fn(&Recorded) -> bool) -> bool {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if done(&self.state.lock().expect("the record")) {
                    return true;
                }
                if Instant::now() >= deadline {
                    eprintln!("timed out waiting for {what}");
                    return false;
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
    }

    impl Drop for LeaseStandIn {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
            let _ = std::fs::remove_file(&self.socket);
        }
    }

    /// Answer the request lines of one connection until the client closes.
    ///
    /// Bytes are read rather than lines because the stream carries a short read
    /// timeout: a timeout must not lose a half-read request, and the loop has to
    /// notice `stop` so that dropping the stand-in can end this thread.
    fn serve_connection(
        stream: &UnixStream,
        state: &Arc<Mutex<Recorded>>,
        replies: &mut VecDeque<Reply>,
        stop: &AtomicBool,
    ) {
        if stream
            .set_read_timeout(Some(Duration::from_millis(20)))
            .is_err()
        {
            return;
        }
        let mut reader = match stream.try_clone() {
            Ok(reader) => reader,
            Err(_) => return,
        };
        let mut buffered: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            match reader.read(&mut chunk) {
                Ok(0) => {
                    state.lock().expect("the record").eofs += 1;
                    return;
                }
                Ok(read) => buffered.extend_from_slice(&chunk[..read]),
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                Err(_) => return,
            }
            while let Some(end) = buffered.iter().position(|byte| *byte == b'\n') {
                let raw: Vec<u8> = buffered.drain(..=end).collect();
                let line = String::from_utf8_lossy(&raw[..raw.len() - 1]).into_owned();
                let request: Request = serde_json::from_str(&line).expect("a request line");
                let id = request.id.clone();
                state.lock().expect("the record").requests.push(request);
                let Some(reply) = replies.pop_front() else {
                    return;
                };
                let answer = match reply {
                    Reply::Result(result) => encode(&Response::success(id, result)),
                    Reply::Delayed(delay, result) => {
                        thread::sleep(delay);
                        encode(&Response::success(id, result))
                    }
                    Reply::Failure(payload) => encode(&Response::failure(
                        id,
                        DOMAIN_ERROR,
                        "the daemon's summary",
                        Some(payload),
                    )),
                    Reply::WrongId(result) => {
                        encode(&Response::success(Some(RequestId::Number(99)), result))
                    }
                    Reply::Garbage => "this is not a response\n".to_owned(),
                    Reply::BareError => encode(&Response::failure(
                        id,
                        DOMAIN_ERROR,
                        "the daemon's summary",
                        None,
                    )),
                    Reply::Close => return,
                };
                if (&*stream).write_all(answer.as_bytes()).is_err() {
                    return;
                }
                state.lock().expect("the record").answered += 1;
            }
        }
    }

    fn encode(response: &Response) -> String {
        format!(
            "{}\n",
            serde_json::to_string(response).expect("a response line")
        )
    }

    fn lend_params() -> ChannelLendParams {
        ChannelLendParams {
            dut: None,
            channels: Some(vec!["serial:0".to_owned()]),
            holder: "download".to_owned(),
            cwd: "/bench".to_owned(),
            target: None,
        }
    }

    /// The document facts a board package supplies for a UART download target.
    ///
    /// Real and self-consistent: the target names the same channel the result
    /// lends, its command uses that port, and the document declares the entry.
    fn board_document() -> LendDocument {
        LendDocument {
            source: CallSource::Board,
            target: "app".to_owned(),
            download: Download {
                targets: vec![Target {
                    name: "app".to_owned(),
                    channel: Some("serial:0".to_owned()),
                    command: vec!["prog".to_owned(), "--port".to_owned(), "{port}".to_owned()],
                    image: Some(PathBuf::from("app.bin")),
                    pre_download: None,
                    post_download: None,
                    success: None,
                }],
            },
            image_base: None,
            channels: vec![ChannelEntryFile {
                channel: "serial:0".to_owned(),
                alias: Some("burn".to_owned()),
                baud_rate: Some(115_200),
                data_bits: None,
                parity: None,
                stop_bits: None,
                flow_control: None,
                line_ending: None,
                buffer_bytes: None,
            }],
        }
    }

    fn lend_result(lease: &str) -> Value {
        json!({
            "lease": lease,
            "hw_id": "hw-1",
            "dut": "front",
            "channels": [{"channel": "serial:0", "port": "/dev/ttyUSB0"}],
            "document": serde_json::to_value(board_document()).expect("a document value"),
        })
    }

    fn release_result(lease: &str) -> Value {
        json!({"lease": lease, "channels": ["serial:0"]})
    }

    fn request_ids(requests: &[Request]) -> Vec<i64> {
        requests
            .iter()
            .map(|request| match &request.id {
                Some(RequestId::Number(id)) => *id,
                other => panic!("expected a numeric request id, got {other:?}"),
            })
            .collect()
    }

    fn request_methods(requests: &[Request]) -> Vec<&str> {
        requests
            .iter()
            .map(|request| request.method.as_str())
            .collect()
    }

    /// One row of a check table: the case name and its own fixture and checked
    /// teardown.
    type Check = (&'static str, fn(&str));

    /// A daemon error arrives as its payload, or as a local failure this build can
    /// describe: the three shapes a one-shot call can see.
    ///
    /// Every case binds its own scripted endpoint, whose `Drop` removes the socket,
    /// so merging them does not merge their fixtures.
    #[test]
    fn daemon_errors_arrive_as_payloads_or_as_local_failures() {
        let cases: [Check; 3] = [
            (
                "a structured payload",
                daemon_error_preservation_keeps_kind_message_and_hint,
            ),
            (
                "a line this build cannot decode",
                daemon_error_preservation_leaves_a_decode_failure_local,
            ),
            (
                "an error without data",
                daemon_error_preservation_without_data_stays_unstructured,
            ),
        ];
        for (case, check) in cases {
            check(case);
        }
    }

    /// A lease session is one connection carrying the contracts' payloads and
    /// results unchanged.
    ///
    /// Every case binds its own scripted daemon, whose `Drop` stops the handler and
    /// removes the socket, so merging them does not merge their fixtures.
    #[test]
    fn a_lease_session_carries_every_request_on_one_connection() {
        let cases: [Check; 2] = [
            (
                "advancing ids on one connection",
                lease_requests_share_one_connection_and_advance_their_ids,
            ),
            ("payloads and results", lease_payloads_round_trip_exactly),
        ];
        for (case, check) in cases {
            check(case);
        }
    }

    /// A lease session that cannot attribute what it reads ends, and it never
    /// reconnects: a new connection would be a new owner.
    ///
    /// Every case binds its own scripted daemon, whose `Drop` stops the handler and
    /// removes the socket, so merging them does not merge their fixtures.
    #[test]
    fn an_unattributable_answer_ends_the_session_without_reconnecting() {
        let cases: [Check; 4] = [
            (
                "a lost answer",
                a_lost_answer_finishes_the_session_without_reconnecting,
            ),
            (
                "an answer for another request",
                an_answer_for_another_request_finishes_the_session,
            ),
            (
                "an unreadable answer",
                an_unreadable_answer_finishes_the_session,
            ),
            (
                "an error without its payload",
                an_unstructured_error_answer_finishes_the_session,
            ),
        ];
        for (case, check) in cases {
            check(case);
        }
    }

    /// Ownership is the session's one connection: a refusal is about the request,
    /// not the connection, and what the session still holds ends with it.
    ///
    /// Every case binds its own scripted daemon or endpoint, whose `Drop` stops the
    /// handler and removes the socket, so merging them does not merge their
    /// fixtures.
    #[test]
    fn lease_ownership_survives_a_refusal_and_ends_with_the_session() {
        let cases: [Check; 4] = [
            (
                "a refused lend",
                a_refused_lend_keeps_its_payload_and_is_not_retried,
            ),
            (
                "a dropped session",
                dropping_the_session_closes_the_owning_connection,
            ),
            (
                "a missing endpoint",
                lease_connect_to_a_missing_endpoint_is_not_running,
            ),
            (
                "the one-shot helper",
                the_one_shot_helper_opens_a_connection_per_call,
            ),
        ];
        for (case, check) in cases {
            check(case);
        }
    }

    /// One socket carries every lease request of a session; only the ids advance.
    fn lease_requests_share_one_connection_and_advance_their_ids(case: &str) {
        let stand_in = LeaseStandIn::new(
            "persistent",
            vec![
                Reply::Result(lend_result("lease-1")),
                Reply::Result(release_result("lease-1")),
                Reply::Result(lend_result("lease-2")),
            ],
        );
        let mut session = LeaseSession::connect_socket(&stand_in.socket, Duration::from_secs(5))
            .expect("a lease session");

        assert_eq!(
            session.lend(&lend_params()).expect("a lend").lease,
            "lease-1",
            "{case}: the first lend carries its lease"
        );
        assert_eq!(
            session.release("lease-1").expect("a release").lease,
            "lease-1",
            "{case}: the release names the same lease"
        );
        assert_eq!(
            session.lend(&lend_params()).expect("a second lend").lease,
            "lease-2",
            "{case}: a later lend gets a new lease on the same connection"
        );

        assert!(
            stand_in.wait_for(&format!("{case}: three answers"), |record| record.answered
                == 3)
        );
        let requests = stand_in.requests();
        assert_eq!(
            request_ids(&requests),
            [1, 2, 3],
            "{case}: request ids advance monotonically"
        );
        assert_eq!(
            request_methods(&requests),
            [
                METHOD_CHANNEL_LEND,
                METHOD_CHANNEL_RELEASE,
                METHOD_CHANNEL_LEND
            ],
            "{case}: every method went down the same connection"
        );
        assert_eq!(
            stand_in.connections(),
            1,
            "{case}: a lease session never changes connection"
        );
    }

    /// Payloads are the contracts' shapes, and results are the contracts' types.
    fn lease_payloads_round_trip_exactly(case: &str) {
        let stand_in = LeaseStandIn::new(
            "payloads",
            vec![
                Reply::Result(json!({
                    "lease": "lease-7",
                    "hw_id": "hw-1",
                    "dut": "front",
                    "channels": [
                        {"channel": "serial:0", "port": "/dev/ttyUSB0"},
                        {"channel": "serial:1", "port": "/dev/ttyUSB1"},
                    ],
                    "document": serde_json::to_value(board_document())
                        .expect("a document value"),
                })),
                Reply::Result(release_result("lease-7")),
                Reply::Result(lend_result("lease-8")),
            ],
        );
        let mut session = LeaseSession::connect_socket(&stand_in.socket, Duration::from_secs(5))
            .expect("a lease session");

        let params = ChannelLendParams {
            dut: Some("front".to_owned()),
            channels: Some(vec!["burn".to_owned(), "serial:1".to_owned()]),
            holder: "download".to_owned(),
            cwd: "/bench".to_owned(),
            target: None,
        };
        assert_eq!(
            session.lend(&params).expect("a lend"),
            ChannelLendResult {
                lease: "lease-7".to_owned(),
                hw_id: "hw-1".to_owned(),
                dut: "front".to_owned(),
                channels: vec![
                    ChannelLeasePort {
                        channel: SERIAL0,
                        port: "/dev/ttyUSB0".to_owned(),
                    },
                    ChannelLeasePort {
                        channel: SERIAL1,
                        port: "/dev/ttyUSB1".to_owned(),
                    },
                ],
                document: board_document(),
            },
            "{case}: the result is the contracts' type, every member intact"
        );
        assert_eq!(
            session.release("lease-7").expect("a release"),
            ChannelReleaseResult {
                lease: "lease-7".to_owned(),
                channels: vec![SERIAL0],
            },
            "{case}: the release result is the contracts' type"
        );
        session.lend(&lend_params()).expect("a bare lend");

        assert!(
            stand_in.wait_for(&format!("{case}: three answers"), |record| record.answered
                == 3)
        );
        let requests = stand_in.requests();
        assert_eq!(
            requests[0].params,
            Some(json!({
                "dut": "front",
                "channels": ["burn", "serial:1"],
                "holder": "download",
                "cwd": "/bench",
            })),
            "{case}: the lend request carries the contract's parameters"
        );
        assert_eq!(
            requests[1].params,
            Some(json!({"lease": "lease-7"})),
            "{case}: the release request carries only its lease"
        );
        assert_eq!(
            requests[2].params,
            Some(json!({"channels": ["serial:0"], "holder": "download", "cwd": "/bench"})),
            "{case}: an unset DUT is absent from the wire rather than null"
        );
    }

    /// A refused lend keeps the daemon's payload and is asked exactly once.
    fn a_refused_lend_keeps_its_payload_and_is_not_retried(case: &str) {
        let payload = ErrorPayload::new(ErrorKind::ChannelLent, "serial:0 is lent to `tool`")
            .with_hint("release it first");
        let stand_in = LeaseStandIn::new(
            "refused",
            vec![
                Reply::Failure(payload.clone()),
                Reply::Result(release_result("lease-1")),
            ],
        );
        let mut session = LeaseSession::connect_socket(&stand_in.socket, Duration::from_secs(5))
            .expect("a lease session");

        match session.lend(&lend_params()) {
            Err(LeaseFailure::Daemon(answer)) => {
                assert_eq!(answer, payload, "{case}: kind, message and hint survive")
            }
            other => panic!("{case}: expected the daemon payload, got {other:?}"),
        }
        assert_eq!(
            stand_in.requests().len(),
            1,
            "{case}: a refused lend is never retried"
        );

        // The refusal was about the request, not the connection, so the session
        // that owns an earlier lease is still that owner.
        session.release("lease-1").expect("a release");
        assert!(
            stand_in.wait_for(&format!("{case}: two answers"), |record| record.answered
                == 2)
        );
        assert_eq!(
            stand_in.connections(),
            1,
            "{case}: the session keeps the one connection it owns"
        );
    }

    /// A lost answer ends the session: it neither reconnects nor re-lends.
    fn a_lost_answer_finishes_the_session_without_reconnecting(case: &str) {
        let stand_in = LeaseStandIn::new("lost", vec![Reply::Close]);
        let mut session = LeaseSession::connect_socket(&stand_in.socket, Duration::from_secs(5))
            .expect("a lease session");

        match session.lend(&lend_params()) {
            Err(LeaseFailure::Unavailable(failure)) => {
                assert!(
                    failure.detail.contains("without answering"),
                    "{case}: {}",
                    failure.detail
                )
            }
            other => panic!("{case}: expected a local failure, got {other:?}"),
        }
        assert!(
            matches!(session.lend(&lend_params()), Err(LeaseFailure::Finished)),
            "{case}: the session refuses to lend again: that would be a new owner"
        );

        assert_eq!(
            stand_in.requests().len(),
            1,
            "{case}: the lend was asked once only"
        );
        assert_eq!(
            stand_in.connections(),
            1,
            "{case}: a lost answer never reconnects"
        );
    }

    /// An answer for another request cannot be attributed, so the session ends.
    fn an_answer_for_another_request_finishes_the_session(case: &str) {
        let stand_in =
            LeaseStandIn::new("out-of-step", vec![Reply::WrongId(lend_result("lease-1"))]);
        let mut session = LeaseSession::connect_socket(&stand_in.socket, Duration::from_secs(5))
            .expect("a lease session");

        match session.lend(&lend_params()) {
            Err(LeaseFailure::Unavailable(failure)) => {
                assert!(
                    failure.detail.contains("expected 1"),
                    "{case}: {}",
                    failure.detail
                )
            }
            other => panic!("{case}: expected a local failure, got {other:?}"),
        }
        assert!(
            matches!(session.release("lease-1"), Err(LeaseFailure::Finished)),
            "{case}: a session that ended cannot release"
        );
        assert!(
            stand_in.wait_for(
                &format!("{case}: the daemon to see the close"),
                |record| record.eofs == 1
            ),
            "{case}: the daemon sees the close, which releases anything still lent"
        );
    }

    /// A line this build cannot read is a local failure, not a daemon payload.
    fn an_unreadable_answer_finishes_the_session(case: &str) {
        let stand_in = LeaseStandIn::new("garbage-lease", vec![Reply::Garbage]);
        let mut session = LeaseSession::connect_socket(&stand_in.socket, Duration::from_secs(5))
            .expect("a lease session");

        match session.lend(&lend_params()) {
            Err(LeaseFailure::Unavailable(failure)) => {
                assert!(
                    failure.detail.contains("cannot read"),
                    "{case}: {}",
                    failure.detail
                )
            }
            other => panic!("{case}: expected a local failure, got {other:?}"),
        }
        assert!(
            matches!(session.lend(&lend_params()), Err(LeaseFailure::Finished)),
            "{case}: a line this build cannot read ends the session"
        );
    }

    /// An error answer without its payload cannot be attributed to the request,
    /// so it ends the session and later calls never touch the wire.
    fn an_unstructured_error_answer_finishes_the_session(case: &str) {
        let stand_in = LeaseStandIn::new(
            "bare-error",
            vec![Reply::Result(lend_result("lease-1")), Reply::BareError],
        );
        let mut session = LeaseSession::connect_socket(&stand_in.socket, Duration::from_secs(5))
            .expect("a lease session");
        session.lend(&lend_params()).expect("a lend");

        match session.release("lease-1") {
            Err(LeaseFailure::Unavailable(failure)) => {
                assert!(
                    failure.detail.contains("cannot attribute"),
                    "{case}: {}",
                    failure.detail
                )
            }
            other => panic!("{case}: expected a local failure, got {other:?}"),
        }
        assert!(
            matches!(session.lend(&lend_params()), Err(LeaseFailure::Finished)),
            "{case}: the session ends instead of reusing an answer it cannot attribute"
        );
        assert_eq!(
            stand_in.requests().len(),
            2,
            "{case}: the later call is refused locally and does no I/O"
        );
        assert_eq!(
            stand_in.connections(),
            1,
            "{case}: an unattributable answer never reconnects"
        );
        assert!(
            stand_in.wait_for(
                &format!("{case}: the daemon to see the close"),
                |record| record.eofs == 1
            ),
            "{case}: the session shuts the socket down, which releases the daemon's lease"
        );
    }

    /// Dropping the session closes the connection that owns the lease.
    fn dropping_the_session_closes_the_owning_connection(case: &str) {
        let stand_in = LeaseStandIn::new("drop", vec![Reply::Result(lend_result("lease-1"))]);
        let mut session = LeaseSession::connect_socket(&stand_in.socket, Duration::from_secs(5))
            .expect("a lease session");
        session.lend(&lend_params()).expect("a lend");

        drop(session);

        assert!(
            stand_in.wait_for("the connection to close", |record| record.eofs == 1),
            "{case}: the daemon sees the owner leave when the session is dropped"
        );
        assert_eq!(
            stand_in.connections(),
            1,
            "{case}: the session keeps the one connection it owns"
        );
    }

    /// No endpoint is "nothing is running", exactly like the one-shot probe.
    fn lease_connect_to_a_missing_endpoint_is_not_running(case: &str) {
        let socket = std::env::temp_dir().join(format!(
            "hand-lease-missing-{}-missing.sock",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&socket);
        match LeaseSession::connect_socket(&socket, Duration::from_millis(500)) {
            Err(LeaseFailure::NotRunning) => {}
            other => panic!("{case}: expected NotRunning, got {other:?}"),
        }
    }

    /// `device.run` waits past `IO_TIMEOUT` for its answer and leaves the session
    /// usable with its read timeout restored.
    #[test]
    fn run_waits_past_io_timeout_and_keeps_the_session_usable() {
        let run_delay = IO_TIMEOUT + Duration::from_millis(500);
        let expected_run = DeviceRunResult {
            hw_id: "hw-1".to_owned(),
            function: "pre_download".to_owned(),
            source: CallSource::Local,
            document: "/bench/product/plugin.json".to_owned(),
            script: "/bench/product/script.py".to_owned(),
            stdout: "ready\n".to_owned(),
            truncated: false,
            injected: false,
        };
        let run_value = serde_json::to_value(&expected_run).expect("a run result value");
        let stand_in = LeaseStandIn::new(
            "run-no-deadline",
            vec![
                Reply::Result(lend_result("lease-1")),
                Reply::Delayed(run_delay, run_value),
                Reply::Result(release_result("lease-1")),
            ],
        );
        let mut session =
            LeaseSession::connect_socket(&stand_in.socket, IO_TIMEOUT).expect("a lease session");

        assert_eq!(
            session.lend(&lend_params()).expect("a lend").lease,
            "lease-1"
        );
        let started = Instant::now();
        let run = session
            .run("hw-1", "pre_download", "/bench")
            .expect("a run that outlives IO_TIMEOUT must succeed");
        assert_eq!(run, expected_run);
        assert!(
            started.elapsed() > IO_TIMEOUT,
            "the scripted daemon must wait past IO_TIMEOUT before answering"
        );
        assert_eq!(
            session
                .connection
                .reader
                .get_ref()
                .read_timeout()
                .expect("the session read timeout"),
            Some(IO_TIMEOUT),
            "the session must restore its read timeout after `device.run`"
        );
        assert_eq!(
            session.release("lease-1").expect("a release").lease,
            "lease-1"
        );

        assert!(
            stand_in.wait_for("three answers", |record| record.answered == 3),
            "all three exchanges must be answered"
        );
        let requests = stand_in.requests();
        assert_eq!(request_ids(&requests), [1, 2, 3]);
        assert_eq!(
            request_methods(&requests),
            [
                METHOD_CHANNEL_LEND,
                METHOD_DEVICE_RUN,
                METHOD_CHANNEL_RELEASE,
            ]
        );
        assert_eq!(
            requests[1].params,
            Some(json!({
                "device": "hw-1",
                "function": "pre_download",
                "cwd": "/bench",
            }))
        );
        assert_eq!(
            stand_in.connections(),
            1,
            "the session must keep its single connection"
        );
    }

    /// The one-shot helper opens a connection per call, which is exactly why a
    /// lease cannot use it: its owner would end before the answer was read.
    fn the_one_shot_helper_opens_a_connection_per_call(case: &str) {
        let stand_in = LeaseStandIn::new(
            "one-shot-lease",
            vec![
                Reply::Result(lend_result("lease-1")),
                Reply::Result(lend_result("lease-2")),
            ],
        );
        let params = Some(json!({
            "channels": ["serial:0"],
            "holder": "download",
            "cwd": "/bench",
        }));
        for _ in 0..2 {
            match call_socket_with_params(
                &stand_in.socket,
                METHOD_CHANNEL_LEND,
                params.clone(),
                Duration::from_secs(5),
            ) {
                Answer::Result(_) => {}
                other => panic!("{case}: expected a result, got {other:?}"),
            }
        }
        assert!(
            stand_in.wait_for(&format!("{case}: two connections"), |record| record
                .connections
                == 2)
        );
    }
}

/// The Windows transport's own contracts: what a connect reports and what the
/// configured read budget does when the peer has nothing to say.
#[cfg(all(test, windows))]
mod windows_tests {
    use super::{
        call_socket, connect, probe_with_timeout, wait_until_gone, Answer, Connection, Probe,
    };
    use hand_contracts::{RequestId, Response, METHOD_DAEMON_STOP};
    use hand_daemon::Endpoint;
    use std::io::{BufRead, BufReader};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

    /// An endpoint no daemon answers, named the way the daemon names its pipe.
    fn scratch_endpoint(test: &str) -> Endpoint {
        let base = std::env::temp_dir().join(format!("hand-client-{}-{test}", std::process::id()));
        Endpoint::in_dir(base).expect("an endpoint")
    }

    /// The one instance a stand-in peer serves from.
    fn instance(name: &Path) -> tokio::net::windows::named_pipe::NamedPipeServer {
        use tokio::net::windows::named_pipe::{PipeMode, ServerOptions};

        ServerOptions::new()
            .pipe_mode(PipeMode::Byte)
            .first_pipe_instance(true)
            .create(name)
            .expect("a stand-in pipe")
    }

    /// A stand-in daemon that accepts one connection, answers its first request
    /// line with `answer`, and then stops - closing the pipe behind it.
    ///
    /// The caller returns only once the instance exists, so its own request cannot
    /// arrive before there is a pipe to answer it.
    fn answering_peer(name: std::path::PathBuf, answer: String) -> thread::JoinHandle<()> {
        let (ready, created) = std::sync::mpsc::channel();
        let peer = thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a stand-in runtime");
            runtime.block_on(async move {
                let server = instance(&name);
                let _ = ready.send(());
                server.connect().await.expect("a client connects");
                let (read_half, mut write_half) = tokio::io::split(server);
                let mut reader = tokio::io::BufReader::new(read_half);
                let mut line = String::new();
                let _ = reader.read_line(&mut line).await;
                let _ = write_half.write_all(answer.as_bytes()).await;
                let _ = write_half.flush().await;
            });
        });
        created.recv().expect("the stand-in created its instance");
        peer
    }

    /// A stand-in daemon that accepts one connection and never answers.
    fn silent_peer(name: std::path::PathBuf, done: Arc<AtomicBool>) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a stand-in runtime");
            runtime.block_on(async move {
                let server = instance(&name);
                server.connect().await.expect("a client connects");
                while !done.load(Ordering::SeqCst) {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            });
        })
    }

    /// Connect once the stand-in has created its instance.
    fn connect_when_ready(name: &Path) -> Connection {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match connect(name, None) {
                Ok(connection) => return connection,
                Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
                Err(error) => panic!("cannot connect to {}: {error}", name.display()),
            }
        }
    }

    /// A read on a peer that never answers ends at the configured budget.
    #[test]
    fn a_read_on_a_silent_peer_times_out_at_the_configured_budget() {
        let endpoint = scratch_endpoint("silent");
        let done = Arc::new(AtomicBool::new(false));
        let peer = silent_peer(endpoint.socket_path().to_path_buf(), Arc::clone(&done));

        let connection = connect_when_ready(endpoint.socket_path());
        connection
            .set_read_timeout(Some(Duration::from_millis(250)))
            .expect("a read budget");
        let mut reader = BufReader::new(connection);
        let mut line = String::new();
        let started = Instant::now();
        let error = reader
            .read_line(&mut line)
            .expect_err("a silent peer must not answer");
        let elapsed = started.elapsed();

        assert_eq!(
            error.kind(),
            std::io::ErrorKind::TimedOut,
            "the read must report a timeout, got {error}"
        );
        assert!(
            elapsed >= Duration::from_millis(200),
            "the read must honour the budget instead of failing early: {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_secs(5),
            "the read must not hang past the budget: {elapsed:?}"
        );

        done.store(true, Ordering::SeqCst);
        let _ = peer.join();
    }

    /// A name no pipe answers is a missing daemon, not a broken transport.
    #[test]
    fn an_absent_pipe_reports_no_daemon() {
        let endpoint = scratch_endpoint("absent");
        match probe_with_timeout(&endpoint, Duration::from_millis(250)) {
            Probe::NotRunning => {}
            other => panic!("an absent pipe must report no daemon, got {other:?}"),
        }
    }

    /// A pipe whose only instance is already serving is a busy endpoint, not a
    /// missing daemon: the connect is retried for the whole budget and the probe
    /// reports `ipc-unavailable` naming the pipe.
    #[test]
    fn a_pipe_with_every_instance_in_use_reports_a_busy_endpoint() {
        let endpoint = scratch_endpoint("busy");
        let done = Arc::new(AtomicBool::new(false));
        let peer = silent_peer(endpoint.socket_path().to_path_buf(), Arc::clone(&done));

        // The stand-in creates one instance and accepts one client, so this is the
        // pipe's only instance and it is now serving: every other connect meets
        // `ERROR_PIPE_BUSY` until it is released.
        let _occupant = connect_when_ready(endpoint.socket_path());

        let budget = Duration::from_millis(250);
        let started = Instant::now();
        let probe = probe_with_timeout(&endpoint, budget);
        let elapsed = started.elapsed();

        match probe {
            Probe::Unavailable(failure) => {
                let detail = &failure.detail;
                assert!(
                    detail.contains("in use"),
                    "the detail must say every instance is in use: {detail}"
                );
                assert!(
                    detail.contains(&endpoint.display()),
                    "the detail must name the pipe a reader must inspect: {detail}"
                );
            }
            Probe::NotRunning => panic!("a busy pipe must not be reported as a missing daemon"),
            Probe::Answered(status) => {
                panic!("the occupied pipe cannot have answered a status: {status:?}");
            }
        }
        assert!(
            elapsed >= budget / 2,
            "the connect must be retried for the budget instead of failing at once: {elapsed:?}"
        );

        done.store(true, Ordering::SeqCst);
        let _ = peer.join();
    }

    /// A stopped daemon is reported gone once its pipe name disappears.
    #[test]
    fn a_daemon_stop_round_trip_reports_the_daemon_gone() {
        let endpoint = scratch_endpoint("stop");
        let answer = format!(
            "{}\n",
            serde_json::to_string(&Response::success(
                Some(RequestId::Number(1)),
                serde_json::json!({"stopped": true})
            ))
            .expect("a response line")
        );
        let peer = answering_peer(endpoint.socket_path().to_path_buf(), answer);

        let stop = call_socket(
            endpoint.socket_path(),
            METHOD_DAEMON_STOP,
            Duration::from_secs(5),
        );
        assert!(
            matches!(stop, Answer::Result(_)),
            "the stand-in must answer the stop: {stop:?}"
        );
        peer.join().expect("the stand-in ends");
        assert!(
            wait_until_gone(&endpoint, Duration::from_secs(2)),
            "a closed pipe must report the daemon gone"
        );
    }
}

#[cfg(test)]
mod classifier_tests {
    #[cfg(unix)]
    use super::EPERM;
    use super::{classify_connect_error, Answer};
    use std::io::Error;

    #[cfg(unix)]
    const EACCES: i32 = 13;

    /// A connect the endpoint denies is `ipc-unavailable` naming the endpoint and
    /// saying the daemon was started by another user, never that no daemon runs.
    #[test]
    fn a_denied_connect_is_never_no_daemon() {
        #[cfg(unix)]
        let error = Error::from_raw_os_error(EACCES);
        #[cfg(windows)]
        let error = Error::from_raw_os_error(5);
        match classify_connect_error("endpoint", &error) {
            Answer::Unavailable(failure) => {
                assert!(
                    failure.detail.contains("endpoint"),
                    "the detail names the endpoint: {}",
                    failure.detail
                );
                let hint = failure.hint.expect("a denied connect names its cause");
                assert!(hint.contains("started by another user"), "{hint}");
            }
            other => panic!("a denied connect must stay unavailable, got {other:?}"),
        }
    }

    /// An environment that forbids sockets names the step that reaches the daemon
    /// from outside it.
    #[cfg(unix)]
    #[test]
    fn an_environment_forbidding_sockets_names_the_step_outside_it() {
        match classify_connect_error("endpoint", &Error::from_raw_os_error(EPERM)) {
            Answer::Unavailable(failure) => {
                let hint = failure.hint.expect("a forbidden socket names its cause");
                assert!(hint.contains("forbids Unix sockets"), "{hint}");
                assert!(hint.contains("from outside it"), "{hint}");
            }
            other => panic!("a forbidden socket must stay unavailable, got {other:?}"),
        }
    }

    /// A missing endpoint is no daemon, whatever the host calls the code.
    #[test]
    fn a_missing_endpoint_is_still_no_daemon() {
        let answer = classify_connect_error("endpoint", &Error::from_raw_os_error(2));
        assert!(
            matches!(answer, Answer::NotRunning),
            "an absent endpoint must report no daemon, got {answer:?}"
        );
    }
}
