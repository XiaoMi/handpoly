//! Blocking full-duplex attachment: stdin notifications, stdout rendering, and
//! optional raw recording.
//!
//! The daemon acknowledges `channel.attach` and then owns one dedicated
//! connection. This module starts reading notifications immediately after the
//! acknowledgement, while a blocking stdin thread writes only
//! `channel.input` notifications on a clone of the same socket. Received bytes
//! are decoded once and written to both the selected stdout renderer and the
//! optional record file, so a JSON attachment still records raw binary.
//!
//! A lease pauses delivery without ending the attachment: the daemon keeps the
//! same connection and announces `lent`, `released` and `resumed`, which this
//! module renders as timestamped stderr progress lines. Input typed during a
//! pause is refused by the daemon and warned about once, and refused bytes are
//! never retried.
//!
//! A stdin that ends - end of file, a read failure or the escape exit - is
//! announced with one `channel.inputEnd` notification, and the daemon finishes the
//! delivery it already holds before it closes. On Unix the writing side is also
//! half-closed; on Windows it deliberately is not, because a pipe has no half-close
//! and the client's own shutdown would cut that drain short. The wait for the close
//! is bounded, so a daemon that does not know the announcement cannot hang the
//! attachment. A broken stdout pipe is a quiet detach rather than a command failure.
//!
//! When stdin is a terminal it is held in raw mode for the whole attachment, so
//! a key, a control byte or a partial line reaches the channel as typed. `Ctrl-A`
//! becomes the escape prefix: `Ctrl-A Ctrl-C` ends the attachment and `Ctrl-A`
//! followed by any other byte sends that byte. The mode found at entry is
//! restored on every exit path. stdin that is not a terminal is never touched, so
//! a script keeps byte-exact pipe semantics.
//!
//! On Windows the terminal is the process's own console: the `console` module holds
//! its input mode raw and installs the control-event handler that gives the mode
//! back, so the escape prefix and control bytes as data work as they do on Unix. A
//! redirected stdin is not a console, so it is never probed or changed and keeps the
//! byte-exact path above.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use std::time::Duration;

use hand_contracts::{
    ChannelData, ChannelInputParams, ChannelLeasePhase, ErrorKind, Request, JSONRPC_VERSION,
    NOTIFICATION_CHANNEL_INPUT, NOTIFICATION_CHANNEL_INPUT_END,
};
use hand_daemon::Endpoint;

use crate::client::{self, AttachAnswer, Attachment, AttachmentEvent, Connection};
use crate::error::CliError;
use crate::output::{self, StreamOutcome};
use crate::sys::{finish_input, RawTerminal};

/// How many stdin bytes one `channel.input` notification carries.
const INPUT_CHUNK: usize = 16 * 1024;

/// How long the attachment waits for the daemon to close after stdin ended.
///
/// A daemon from an older build answers the announcement with `invalid-request` and
/// keeps the connection open; a protocol mismatch is not worth hanging the user's
/// terminal for, so the wait after the announcement is bounded and what was already
/// read is delivered regardless.
const DRAIN_BOUND: Duration = Duration::from_secs(2);

/// The escape prefix a raw terminal reserves: `Ctrl-A`.
const ESCAPE_PREFIX: u8 = 0x01;

/// The byte that ends an attachment when it follows the prefix: `Ctrl-C`.
const ESCAPE_EXIT: u8 = 0x03;

/// Where the escape machine stands between stdin bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EscapeState {
    /// No prefix is pending: a byte is data unless it starts an escape.
    Ground,
    /// A prefix is pending: the next byte decides what is sent.
    Prefix,
}

/// What feeding one stdin byte produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Escape {
    /// The byte is stream data and must be sent.
    Emit(u8),
    /// The byte was consumed as state; nothing is sent for it.
    Held,
    /// The exit sequence completed and the attachment must end.
    Exit,
}

/// Feed one stdin byte to the escape machine.
///
/// The prefix itself is never emitted: it either takes the next byte as state,
/// sends a literal `0x01`, or ends the attachment. State lives across reads, so
/// a prefix at the end of one read is resolved by the first byte of a later one.
fn escape_step(state: EscapeState, byte: u8) -> (EscapeState, Escape) {
    match (state, byte) {
        (EscapeState::Ground, ESCAPE_PREFIX) => (EscapeState::Prefix, Escape::Held),
        (EscapeState::Ground, byte) => (EscapeState::Ground, Escape::Emit(byte)),
        (EscapeState::Prefix, ESCAPE_EXIT) => (EscapeState::Ground, Escape::Exit),
        (EscapeState::Prefix, ESCAPE_PREFIX) => (EscapeState::Ground, Escape::Emit(ESCAPE_PREFIX)),
        (EscapeState::Prefix, byte) => (EscapeState::Ground, Escape::Emit(byte)),
    }
}

/// Apply the escape machine to one stdin read.
///
/// Returns the bytes to send and whether the read completed the exit sequence.
/// Emitted bytes keep capture order; bytes after the terminator in the same read
/// are dropped, because the user typed them after asking to leave. A read that
/// ends with a pending prefix sends nothing for it and leaves it as state.
fn escape_read(state: &mut EscapeState, read: &[u8]) -> (Vec<u8>, bool) {
    let mut emitted = Vec::with_capacity(read.len());
    for &byte in read {
        let (next, action) = escape_step(*state, byte);
        *state = next;
        match action {
            Escape::Emit(byte) => emitted.push(byte),
            Escape::Held => {}
            Escape::Exit => return (emitted, true),
        }
    }
    (emitted, false)
}

/// Create or truncate the attachment record file.
///
/// Opening happens before the attach request, so a path this process cannot use
/// fails locally and leaves the daemon and the channel untouched.
///
/// # Errors
/// Fails when the file cannot be created, truncated or opened for writing.
pub fn open_record(path: &Path) -> Result<File, CliError> {
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(path)
        .map_err(|error| {
            CliError::internal(format!(
                "cannot open the record file {}: {error}",
                path.display()
            ))
            .with_hint("choose a writable path; the file is created or truncated")
        })
}

/// Attach, stream until either side closes, and detach.
///
/// `record` is already open and truncated; received bytes go there verbatim even
/// when `json` frames stdout. The acknowledgement itself is not printed.
///
/// # Errors
/// Forwards a structured daemon failure, reports a malformed daemon payload as
/// `ipc-unavailable`, and reports local record/stdout failures as `internal`. A
/// terminal that cannot be put into raw mode, or that cannot be restored after
/// the attachment, is `internal` too.
pub fn run(
    endpoint: &Endpoint,
    params: serde_json::Value,
    record: Option<File>,
    json: bool,
) -> Result<(), CliError> {
    let (_ack, mut attachment) = match client::attach(endpoint, params) {
        AttachAnswer::Attached { ack, attachment } => (ack, attachment),
        AttachAnswer::Daemon(payload) => return Err(CliError::daemon(payload)),
        AttachAnswer::NotRunning => {
            return Err(CliError::new(
                ErrorKind::IpcUnavailable,
                format!(
                    "the daemon at {} stopped before accepting the attachment",
                    endpoint.display()
                ),
            )
            .with_hint(crate::ipc::LAZY_START_HINT));
        }
        AttachAnswer::Unavailable(failure) => {
            return Err(crate::ipc::transport_failure(failure, endpoint));
        }
    };

    let writer = match attachment.writer() {
        Ok(writer) => writer,
        Err(error) => {
            attachment.close();
            return Err(CliError::new(
                ErrorKind::IpcUnavailable,
                format!("cannot prepare attachment input: {error}"),
            ));
        }
    };
    // Raw mode begins after the acknowledgement and before replay, so replayed
    // bytes reach an unmangled terminal and a key typed during replay is already
    // escaped.
    let mut terminal = match RawTerminal::begin() {
        Ok(terminal) => terminal,
        Err(error) => {
            attachment.close();
            return Err(error);
        }
    };
    let escaping = terminal.is_some();
    // The stdin thread announces end of input on the wire and signals the pump here,
    // which is what lets the pump bound its wait for the daemon to close.
    let (announced, ended) = std::sync::mpsc::channel();
    let input = match thread::Builder::new()
        .name("hand-channel-input".to_owned())
        .spawn(move || write_input(writer, escaping, announced))
    {
        Ok(input) => input,
        Err(error) => {
            attachment.close();
            return Err(CliError::internal(format!(
                "cannot start the attachment input thread: {error}"
            )));
        }
    };

    let outcome = pump_output(&mut attachment, record, json, EndOfInput::new(ended));
    // Closing the connection also unblocks a writer that is between reads.
    attachment.close();
    // A blocking stdin read cannot be cancelled from here. The thread is joined
    // when it has already ended (the ordinary stdin-close path); otherwise it is
    // detached and the process exits, which closes the socket it still holds.
    if input.is_finished() {
        let _ = input.join();
    }
    if let Some(terminal) = terminal.as_mut() {
        // The ordinary path restores explicitly, so a terminal left behind is a
        // reported failure rather than a silent one. An attachment that already
        // failed keeps its own structured cause.
        match terminal.restore() {
            Ok(()) => {}
            Err(_) if outcome.is_err() => {}
            Err(error) => return Err(error),
        }
    }
    outcome
}

/// The one-way word that the stdin thread has announced end of input (or is writing
/// the announcement right now).
///
/// The signal crosses from the stdin thread to the pump over a channel, and it is
/// remembered here because the pump looks for it on more than one read outcome while
/// the channel carries exactly one message: a second `try_recv` would report a
/// disconnected sender rather than a second announcement.
struct EndOfInput {
    signal: Receiver<()>,
    announced: bool,
}

impl EndOfInput {
    fn new(signal: Receiver<()>) -> Self {
        Self {
            signal,
            announced: false,
        }
    }

    /// Whether the stdin thread has announced, now or earlier.
    fn announced(&mut self) -> bool {
        if !self.announced && self.signal.try_recv().is_ok() {
            self.announced = true;
        }
        self.announced
    }
}

/// How far an attachment is through the pause its refusals belong to.
///
/// The state is what decides whether a later refusal or captured byte continues
/// the pause or starts a new one: a warning is printed once per pause, so only
/// proven recovery, or live data proving an uncommitted reservation rolled back,
/// ends it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pause {
    /// No refusal has been seen since the last recovery.
    None,
    /// A refusal proved a pause, but no committed notice has arrived yet.
    Tentative,
    /// A committed lease is announced and has not ended.
    Lent,
    /// The lease ended and capture has not returned.
    Recovering,
}

/// Read notifications until the daemon closes, the bound expires, or it fails.
///
/// The read timeout is what bounds the wait after the announcement, and it has to be
/// armed before the read that needs it: a signal that arrives while this thread is
/// inside a blocking read cannot arm anything. Armed up front, a timeout before the
/// announcement is only an idle wake-up and the wait goes on unbounded; after the
/// announcement a timeout is the bound expiring, and what has been read is the
/// delivery.
fn pump_output(
    attachment: &mut Attachment,
    mut record: Option<File>,
    json: bool,
    mut ended: EndOfInput,
) -> Result<(), CliError> {
    let mut pause = Pause::None;
    let mut warned = false;
    if let Err(error) = attachment.set_read_timeout(Some(DRAIN_BOUND)) {
        return Err(CliError::new(
            ErrorKind::IpcUnavailable,
            format!("cannot bound the attachment's wait for the daemon: {error}"),
        ));
    }
    loop {
        match attachment.next() {
            AttachmentEvent::Closed => return Ok(()),
            AttachmentEvent::TimedOut => {
                if ended.announced() {
                    return Ok(());
                }
            }
            AttachmentEvent::Lease(params) => {
                match &params.phase {
                    ChannelLeasePhase::Lent { .. } => pause = Pause::Lent,
                    ChannelLeasePhase::Released => pause = Pause::Recovering,
                    ChannelLeasePhase::Resumed => {
                        pause = Pause::None;
                        warned = false;
                    }
                }
                output::attachment_lease(&params)?;
            }
            AttachmentEvent::InputRefused(params) => {
                if !warned {
                    output::attachment_input_refused(params.channel)?;
                    warned = true;
                }
                if pause == Pause::None {
                    pause = Pause::Tentative;
                }
            }
            AttachmentEvent::Error(payload) => {
                if ended.announced() && payload.kind == ErrorKind::InvalidRequest {
                    // A daemon that does not know the announcement refuses it, which is
                    // the mismatch the bound exists for. The delivery it already granted
                    // is complete, so the refusal ends the attachment the way the bound
                    // would instead of failing a command over a message that daemon was
                    // never meant to understand.
                    return Ok(());
                }
                return Err(CliError::daemon(payload));
            }
            AttachmentEvent::Failure(detail) => {
                return Err(CliError::new(ErrorKind::IpcUnavailable, detail)
                    .with_hint("run `hand channel read` for retained bytes and retry the attach"));
            }
            AttachmentEvent::Data(params) => {
                if pause == Pause::Tentative {
                    pause = Pause::None;
                    warned = false;
                }
                let bytes = params.data.decode().ok_or_else(|| {
                    CliError::new(
                        ErrorKind::IpcUnavailable,
                        "the daemon sent channel data that is not valid base64",
                    )
                })?;
                if let Some(file) = record.as_mut() {
                    file.write_all(&bytes).map_err(|error| {
                        CliError::internal(format!("cannot write the record file: {error}"))
                    })?;
                }
                if output::attachment_data(&params, &bytes, json)? == StreamOutcome::Closed {
                    return Ok(());
                }
            }
        }
    }
}

/// Write stdin chunks as id-less `channel.input` notifications and announce the end
/// of input, telling the pump that the announcement is on its way.
///
/// Input never gains a line ending: only the daemon applies configured line
/// endings, and only for `channel.send` text. When `escaping` is set, the raw
/// terminal's escape machine runs first, so the prefix never reaches the channel
/// and a read that yields no byte sends no notification. The exit sequence ends the
/// loop the same way end of file does.
fn write_input(writer: Connection, escaping: bool, announced: Sender<()>) {
    let stdin = std::io::stdin();
    let mut stdin = stdin.lock();
    write_input_from(&mut stdin, writer, escaping, announced);
}

/// The input loop of [`write_input`], over any stdin-shaped source.
///
/// It is separated from the process's own stdin so a test can hand it a pipe of
/// bytes and observe what reaches the channel.
///
/// End of file, a read error, a failed write or the exit sequence all end the loop,
/// and every one of them is followed by the end-of-input announcement: the daemon
/// cannot see stdin, so the announcement is how it learns the input half is done. On
/// Unix the writing side is then half-closed, which the daemon sees as the same end;
/// on Windows it deliberately is not, because a pipe has no half-close and the
/// client's own shutdown would cut the drain short.
///
/// The word to the pump goes out *before* the announcement is written, and that order
/// is what makes the daemon's refusal readable: a pipe can be drained by the peer
/// while this thread is still inside the write, so a pump that saw `invalid-request`
/// first would have to decide about an announcement whose arrival it had not yet been
/// told about. Announcing first means a refusal can only be read by a pump that has
/// already been told. The cost is the other order's guarantee - a write blocked for
/// the whole bound lets the pump give up first - and that is the case where the daemon
/// has stopped reading anyway, which its own "connection ended without the
/// announcement" clause covers.
fn write_input_from(
    source: &mut impl Read,
    mut writer: Connection,
    escaping: bool,
    announced: Sender<()>,
) {
    let mut buffer = [0_u8; INPUT_CHUNK];
    let mut state = EscapeState::Ground;
    loop {
        match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                if escaping {
                    let (bytes, exit) = escape_read(&mut state, &buffer[..read]);
                    if !bytes.is_empty() && !send_input(&mut writer, &bytes) {
                        break;
                    }
                    if exit {
                        break;
                    }
                } else if !send_input(&mut writer, &buffer[..read]) {
                    // A pipe keeps its byte-exact path without the copy the
                    // escape machine needs.
                    break;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    let _ = announced.send(());
    send_input_end(&mut writer);
    finish_input(&writer);
}

/// Send one stdin chunk as an id-less `channel.input` notification.
///
/// Returns whether the write succeeded; a failed write ends the attachment the
/// same way a failed read does.
fn send_input(writer: &mut Connection, bytes: &[u8]) -> bool {
    let params = ChannelInputParams {
        data: ChannelData::from_bytes(bytes),
    };
    let Ok(params) = serde_json::to_value(params) else {
        return false;
    };
    send_notification(writer, NOTIFICATION_CHANNEL_INPUT, Some(params))
}

/// Send the id-less `channel.inputEnd` notification that announces stdin's end.
///
/// It carries no parameters: there is nothing to say beyond "no more input", so the
/// envelope stays empty instead of gaining an empty object.
fn send_input_end(writer: &mut Connection) -> bool {
    send_notification(writer, NOTIFICATION_CHANNEL_INPUT_END, None)
}

/// Write one id-less notification as a single line.
///
/// Returns whether the write succeeded; a failed write ends the attachment the same
/// way a failed read does.
fn send_notification(
    writer: &mut Connection,
    method: &str,
    params: Option<serde_json::Value>,
) -> bool {
    let request = Request {
        jsonrpc: JSONRPC_VERSION.to_owned(),
        id: None,
        method: method.to_owned(),
        params,
    };
    let Ok(mut encoded) = serde_json::to_string(&request) else {
        return false;
    };
    encoded.push('\n');
    writer
        .write_all(encoded.as_bytes())
        .and_then(|()| writer.flush())
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::{escape_read, escape_step, Escape, EscapeState, ESCAPE_EXIT, ESCAPE_PREFIX};

    /// One row of the escape machine's table: the case name, the reads a terminal
    /// delivers, and what that machine must emit, end and be left in.
    type ReadCase = (
        &'static str,
        &'static [&'static [u8]],
        (&'static [u8], bool, EscapeState),
    );

    /// Feed `reads` to a fresh machine and report what a terminal would send.
    fn run_reads(reads: &[&[u8]]) -> (Vec<u8>, bool, EscapeState) {
        let mut state = EscapeState::Ground;
        let mut emitted = Vec::new();
        for read in reads {
            let (bytes, exit) = escape_read(&mut state, read);
            emitted.extend(bytes);
            if exit {
                return (emitted, true, state);
            }
        }
        (emitted, false, state)
    }

    /// Ground state turns every byte into data, and the prefix alone is state
    /// rather than a byte.
    #[test]
    fn ground_state_passes_bytes_and_holds_only_the_prefix() {
        assert_eq!(
            run_reads(&[b"ab\x00\xff"]),
            (b"ab\x00\xff".to_vec(), false, EscapeState::Ground),
            "ground bytes: every byte is data"
        );
        assert_eq!(
            escape_step(EscapeState::Ground, ESCAPE_PREFIX),
            (EscapeState::Prefix, Escape::Held),
            "the prefix alone is state, not a byte"
        );
    }

    /// A prefix at the end of one read is resolved by the first byte of the next
    /// one, so the surrounding bytes keep their order.
    #[test]
    fn a_pending_prefix_resolves_from_the_next_byte() {
        let cases: [ReadCase; 4] = [
            (
                "a prefix at the end of a read",
                &[b"a\x01"],
                (b"a", false, EscapeState::Prefix),
            ),
            (
                "the follower resolves the pending prefix",
                &[b"a\x01", b"b"],
                (b"ab", false, EscapeState::Ground),
            ),
            (
                "a read that is only the prefix",
                &[&[ESCAPE_PREFIX]],
                (&[], false, EscapeState::Prefix),
            ),
            (
                "a pending prefix at the end of input",
                &[b"abc\x01"],
                (b"abc", false, EscapeState::Prefix),
            ),
        ];
        for (case, reads, (bytes, exit, state)) in cases {
            assert_eq!(
                run_reads(reads),
                (bytes.to_vec(), exit, state),
                "{case}: the prefix resolves from the bytes around it"
            );
        }
    }

    /// The prefix swallows exactly one following byte: a second prefix sends one
    /// literal prefix, any other byte is sent alone, and the terminator ends the
    /// attachment without sending anything after it.
    #[test]
    fn the_prefix_yields_exactly_one_byte_or_ends_the_attachment() {
        let cases: [ReadCase; 4] = [
            (
                "Ctrl-A Ctrl-A",
                &[&[ESCAPE_PREFIX, ESCAPE_PREFIX]],
                (&[ESCAPE_PREFIX], false, EscapeState::Ground),
            ),
            (
                "Ctrl-A and another byte",
                &[b"\x01x"],
                (b"x", false, EscapeState::Ground),
            ),
            (
                "Ctrl-A Ctrl-C",
                &[&[ESCAPE_PREFIX, ESCAPE_EXIT]],
                (&[], true, EscapeState::Ground),
            ),
            (
                "bytes after the terminator",
                &[b"before\x01\x03after"],
                (b"before", true, EscapeState::Ground),
            ),
        ];
        for (case, reads, (bytes, exit, state)) in cases {
            assert_eq!(
                run_reads(reads),
                (bytes.to_vec(), exit, state),
                "{case}: the prefix resolves to one byte or ends the attachment"
            );
        }
    }
}

/// What a Windows attachment guarantees about stdin: it is data, byte for byte.
#[cfg(all(test, windows))]
mod windows_tests {
    use super::{write_input_from, RawTerminal};
    use crate::client::{self, Connection};
    use hand_contracts::{
        ChannelInputParams, Request, NOTIFICATION_CHANNEL_INPUT, NOTIFICATION_CHANNEL_INPUT_END,
    };
    use hand_daemon::Endpoint;
    use std::io::{Cursor, IsTerminal};
    use std::path::Path;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};
    use tokio::io::AsyncBufReadExt;

    /// An endpoint no other test shares, named the way the daemon names its pipe.
    fn scratch_endpoint(test: &str) -> Endpoint {
        let base = std::env::temp_dir().join(format!("hand-attach-{}-{test}", std::process::id()));
        Endpoint::in_dir(base).expect("an endpoint")
    }

    /// The one instance the stand-in serves from.
    fn instance(name: &Path) -> tokio::net::windows::named_pipe::NamedPipeServer {
        use tokio::net::windows::named_pipe::{PipeMode, ServerOptions};

        ServerOptions::new()
            .pipe_mode(PipeMode::Byte)
            .first_pipe_instance(true)
            .create(name)
            .expect("a stand-in pipe")
    }

    /// Connect once the stand-in has created its instance.
    fn connect_when_ready(name: &Path) -> Connection {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match client::connect_for_test(name) {
                Ok(connection) => return connection,
                Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
                Err(error) => panic!("cannot connect to {}: {error}", name.display()),
            }
        }
    }

    /// Write `input` into a stand-in that decodes every line as a notification, and
    /// return the bytes it received in capture order.
    fn through_pipe(test: &str, input: &[u8], escaping: bool) -> Vec<u8> {
        let endpoint = scratch_endpoint(test);
        let received = Arc::new(Mutex::new(Vec::new()));
        let name = endpoint.socket_path().to_path_buf();
        let peer = {
            let received = Arc::clone(&received);
            thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("a stand-in runtime");
                runtime.block_on(async move {
                    let server = instance(&name);
                    server.connect().await.expect("a client connects");
                    let (read_half, _write_half) = tokio::io::split(server);
                    let mut reader = tokio::io::BufReader::new(read_half);
                    let mut announced = false;
                    loop {
                        let mut line = String::new();
                        match reader.read_line(&mut line).await {
                            Ok(0) | Err(_) => break,
                            Ok(_) => {}
                        }
                        let request: Request =
                            serde_json::from_str(line.trim()).expect("a notification line");
                        if request.method == NOTIFICATION_CHANNEL_INPUT_END {
                            // The announcement ends the stream: nothing follows it but
                            // the client's own disconnect.
                            assert!(
                                request.params.is_none(),
                                "the end-of-input announcement carries no parameters"
                            );
                            announced = true;
                            continue;
                        }
                        assert_eq!(
                            request.method, NOTIFICATION_CHANNEL_INPUT,
                            "only channel.input carries bytes"
                        );
                        let params = request.params.expect("channel.input carries parameters");
                        let params: ChannelInputParams =
                            serde_json::from_value(params).expect("channel.input parameters");
                        let bytes = params.data.decode().expect("base64 channel data");
                        received
                            .lock()
                            .expect("the record")
                            .extend_from_slice(&bytes);
                    }
                    assert!(
                        announced,
                        "the client announces end of input before it disconnects"
                    );
                });
            })
        };

        let connection = connect_when_ready(endpoint.socket_path());
        let mut source = Cursor::new(input.to_vec());
        let (announced, resumed) = std::sync::mpsc::channel();
        write_input_from(&mut source, connection, escaping, announced);
        resumed
            .recv()
            .expect("the input loop reports its announcement");
        peer.join().expect("the stand-in ends");
        let received = received.lock().expect("the record").clone();
        received
    }

    /// The bytes a redirected stdin delivers: `0x01`, `0x03`, text and a newline.
    const INPUT: &[u8] = b"\x01\x03typed\r\n";

    /// A redirected stdin is not a console, so it is never probed as one, nothing is
    /// held raw, and the escape machine never runs: `0x01` is data on a pipe, not a
    /// prefix.
    #[test]
    fn a_redirected_stdin_is_never_probed_as_a_console() {
        if std::io::stdin().is_terminal() {
            // The gate may be run from a console, where that console is this suite's
            // stdin. Probing it would hold it raw and fail on the environment rather
            // than on the behaviour, and the redirected case this test is about cannot
            // be created inside it.
            println!(
                "skipped a_redirected_stdin_is_never_probed_as_a_console: the suite's stdin is a console, and this test needs it redirected"
            );
            return;
        }
        let terminal = RawTerminal::begin().expect("a failed probe is not an error");
        assert!(
            terminal.is_none(),
            "a redirected stdin is not a console, so no mode is held"
        );
        let escaping = terminal.is_some();
        assert!(!escaping, "a redirected stdin is never escaped");
        assert_eq!(
            through_pipe("redirected", INPUT, escaping),
            INPUT,
            "every byte of a redirected stdin reaches the channel unchanged"
        );
    }

    /// A pipe keeps its byte-exact path: `0x01` and `0x03` are data there because
    /// there is no terminal to reserve a prefix on.
    #[test]
    fn piped_input_reaches_the_pipe_byte_exact() {
        assert_eq!(
            through_pipe("byte-exact", INPUT, false),
            INPUT,
            "every byte must reach the channel unchanged"
        );
    }
}
