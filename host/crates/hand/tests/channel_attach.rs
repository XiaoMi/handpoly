//! `channel attach`: blocking full-duplex streaming, stdin input, raw and JSONL
//! stdout, raw recording, detach and error handling, driven through the real
//! `hand` binary against scripted stand-in endpoints.
//!
//! The stand-in owns no channel state: it answers the lazy-start probe, then for
//! each attachment writes an acknowledgement and whatever notifications or
//! structured error the test scripts. That keeps the CLI protocol and process
//! behavior testable without USB hardware.

// Every case drives a stand-in daemon over a Unix domain socket (tests/common).
#![cfg(unix)]

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::attach::{
    parse_jsonl, read_input_exactly, read_value, wait_for_exit, write_ack, write_data, write_error,
    write_json, write_lease, Call, Log,
};
use common::{stderr_json, Sandbox};
use hand_contracts::{
    JSONRPC_VERSION, METHOD_CHANNEL_ATTACH, METHOD_DAEMON_STATUS, NOTIFICATION_CHANNEL_INPUT_END,
};
use serde_json::{json, Value};

/// One row of a check table: the case name and its own fixture and assertions.
type Check = (&'static str, fn(&'static str));

/// The request members a handler needs after the stand-in has classified it.
#[derive(Debug, Clone)]
struct AttachRequest {
    id: Value,
}

/// A stand-in endpoint with one handler invocation per connection.
struct AttachStandIn {
    _cleanup: common::threads::ThreadResource,
    log: Arc<Log>,
}

impl AttachStandIn {
    fn start<F>(sandbox: &Sandbox, handler: F) -> Self
    where
        F: Fn(usize, AttachRequest, UnixStream, BufReader<UnixStream>, Arc<Log>)
            + Send
            + Sync
            + 'static,
    {
        sandbox.own_slot();
        let endpoint = hand_daemon::Endpoint::resolve().expect("the endpoint of the daemon slot");
        hand_daemon::prepare_private_dir(&hand_daemon::state_dir().expect("the state directory"))
            .expect("a usable state directory");
        let socket = endpoint.socket_path().to_path_buf();
        hand_daemon::remove_socket(&socket).expect("a removable stale endpoint");
        let listener = UnixListener::bind(&socket).expect("a stand-in socket");
        listener
            .set_nonblocking(true)
            .expect("a non-blocking listener");
        let endpoint = socket.to_string_lossy().into_owned();

        let stop = Arc::new(AtomicBool::new(false));
        let log = Arc::new(Log::default());
        let attachments = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let thread_stop = Arc::clone(&stop);
        let thread_log = Arc::clone(&log);
        let thread_attachments = Arc::clone(&attachments);
        let handler = Arc::new(handler);
        let registry = sandbox.registry();
        let connections = registry.clone();
        let (completed, completion) = std::sync::mpsc::channel();
        let handle = thread::spawn(move || {
            while !thread_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _peer)) => {
                        stream
                            .set_nonblocking(false)
                            .expect("a blocking accepted connection");
                        let handler = Arc::clone(&handler);
                        let log = Arc::clone(&thread_log);
                        let attachments = Arc::clone(&thread_attachments);
                        let endpoint = endpoint.clone();
                        // Retained only to interrupt a worker that is still blocked at
                        // teardown: it keeps this connection open until the registry is
                        // shut down, so a handler that returns has not closed the peer's
                        // stream. A handler that needs the peer to observe the daemon's
                        // close shuts its own write side down instead.
                        let cancel = stream.try_clone().expect("retained connection");
                        stream
                            .set_read_timeout(Some(common::process::EXECUTION))
                            .expect("bounded stand-in read");
                        stream
                            .set_write_timeout(Some(common::process::EXECUTION))
                            .expect("bounded stand-in write");
                        let (done, finished) = std::sync::mpsc::channel();
                        let worker = thread::spawn(move || {
                            serve_connection(stream, &endpoint, &*handler, &log, &attachments);
                            let _ = done.send(());
                        });
                        common::threads::ThreadResource::retain(
                            &connections,
                            worker,
                            finished,
                            move || {
                                let _ = cancel.shutdown(Shutdown::Both);
                            },
                        )
                        .into_registry();
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => return,
                }
            }
            let _ = completed.send(());
        });
        let cleanup =
            common::threads::ThreadResource::retain(&registry, handle, completion, move || {
                stop.store(true, Ordering::SeqCst)
            });
        Self {
            _cleanup: cleanup,
            log,
        }
    }

    fn log(&self) -> &Log {
        &self.log
    }
}

/// Read the first request, answer the lazy-start probe, and pass an attachment
/// request to the scripted handler.
fn serve_connection(
    stream: UnixStream,
    endpoint: &str,
    handler: &(dyn Fn(usize, AttachRequest, UnixStream, BufReader<UnixStream>, Arc<Log>)
          + Send
          + Sync),
    log: &Arc<Log>,
    attachments: &std::sync::atomic::AtomicUsize,
) {
    let mut reader = match stream.try_clone() {
        Ok(clone) => BufReader::new(clone),
        Err(_) => return,
    };
    let mut writer = stream;
    let Some(request) = read_value(&mut reader) else {
        return;
    };
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if method == METHOD_DAEMON_STATUS {
        write_json(
            &mut writer,
            &json!({
                "jsonrpc": JSONRPC_VERSION,
                "id": 1,
                "result": {
                    "running": true,
                    "pid": 4242,
                    "started_at": "2026-01-01T00:00:00Z",
                    "endpoint": endpoint,
                    "protocol": 1,
                    "connections": 1
                }
            }),
        );
        return;
    }
    let params = request.get("params").cloned();
    let index = attachments.fetch_add(1, Ordering::SeqCst);
    log.calls
        .lock()
        .expect("an unpoisoned call log")
        .push(Call { method, params });
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    handler(index, AttachRequest { id }, writer, reader, Arc::clone(log));
}

/// Answer the announcement the way a daemon that predates it does: `invalid-request`,
/// with the connection left open for the client to close itself.
fn refuse_announcement(writer: &mut UnixStream) {
    write_json(
        writer,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": null,
            "error": {
                "code": hand_contracts::INVALID_REQUEST,
                "message": format!(
                    "unknown method `{}`",
                    hand_contracts::NOTIFICATION_CHANNEL_INPUT_END
                )
            }
        }),
    );
}

/// One id-less `channel.inputRefused` notification naming the attachment.
fn write_input_refused(writer: &mut UnixStream, dut: &str, channel: &str) {
    write_json(
        writer,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "method": hand_contracts::NOTIFICATION_CHANNEL_INPUT_REFUSED,
            "params": {"dut": dut, "channel": channel},
        }),
    );
}

/// The message of one progress line, after its RFC 3339 UTC timestamp.
///
/// The timestamp is this process's rendering time, so only its syntax and its
/// single separating space are asserted.
fn progress_text(line: &str) -> &str {
    let (stamp, text) = line
        .split_once(' ')
        .unwrap_or_else(|| panic!("a progress line carries a timestamp: {line:?}"));
    let bytes = stamp.as_bytes();
    assert_eq!(stamp.len(), 20, "second resolution: {stamp}");
    assert!(
        bytes[..4].iter().all(u8::is_ascii_digit)
            && bytes[5..7].iter().all(u8::is_ascii_digit)
            && bytes[8..10].iter().all(u8::is_ascii_digit),
        "a calendar date: {stamp}"
    );
    assert!(
        bytes[11..13].iter().all(u8::is_ascii_digit)
            && bytes[14..16].iter().all(u8::is_ascii_digit)
            && bytes[17..19].iter().all(u8::is_ascii_digit),
        "a wall-clock time: {stamp}"
    );
    assert_eq!(
        (bytes[4], bytes[7], bytes[10], bytes[13], bytes[16], bytes[19]),
        (b'-', b'-', b'T', b':', b':', b'Z'),
        "RFC 3339 UTC: {stamp}"
    );
    text
}

/// The messages of every progress line on stderr, in the order they were printed.
fn progress_messages(stderr: &[u8]) -> Vec<String> {
    String::from_utf8(stderr.to_vec())
        .expect("progress lines are UTF-8")
        .lines()
        .map(|line| progress_text(line).to_owned())
        .collect()
}

/// A one-way stage counter a stand-in handler and the test thread share.
///
/// The attachment starts immediately after the acknowledgement, so a test that
/// has to type at a particular point in the stream cannot use one pre-filled
/// stdin: it waits for the handler to reach a stage and writes the chunk that
/// stage expects.
#[derive(Default)]
struct Stages {
    reached: Mutex<usize>,
    changed: Condvar,
}

impl Stages {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Announce that the stand-in is ready for the next test action.
    fn reach(&self, stage: usize) {
        *self.reached.lock().expect("an unpoisoned stage") = stage;
        self.changed.notify_all();
    }

    /// Wait until the stand-in reached `stage`, failing after ten seconds.
    fn wait_for(&self, stage: usize) {
        let guard = self.reached.lock().expect("an unpoisoned stage");
        let (guard, timeout) = self
            .changed
            .wait_timeout_while(guard, Duration::from_secs(10), |reached| *reached < stage)
            .expect("a stage wait");
        assert!(
            !timeout.timed_out() && *guard >= stage,
            "the stand-in never reached stage {stage}; it is at {}",
            *guard
        );
    }
}

/// Write one stdin chunk and flush it, so the client reads exactly these bytes.
fn type_bytes(stdin: &mut impl Write, bytes: &[u8]) {
    stdin
        .write_all(bytes)
        .and_then(|()| stdin.flush())
        .expect("write input");
}

/// Everything the attachment writes out, and what it records: replay before
/// live bytes, stdin as data, and a record that holds only received bytes.
///
/// Every case owns its own sandbox and its own checked shutdown, so merging them
/// does not merge their fixtures.
#[test]
fn attach_output_and_record_keep_their_bytes() {
    let cases: [Check; 4] = [
        (
            "the replay and live bytes",
            attach_replays_then_streams_live_raw,
        ),
        (
            "stdin as raw notifications",
            attach_sends_stdin_without_adding_a_line_ending,
        ),
        (
            "a truncated record",
            attach_record_truncates_and_keeps_received_bytes,
        ),
        (
            "JSON mode with a record",
            attach_json_and_record_keep_stdout_and_file_apart,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// End of input reaches a daemon that closes, refuses, stays silent, or breaks a
/// notification in half: each end is the one the protocol promises.
///
/// Every case owns its own sandbox and its own checked shutdown, so merging them
/// does not merge their fixtures.
#[test]
fn end_of_input_is_closed_refused_or_bounded() {
    let cases: [Check; 4] = [
        (
            "a daemon that never closes",
            end_of_input_ends_after_the_bounded_wait,
        ),
        (
            "a daemon that closes",
            end_of_input_waits_for_the_daemon_to_close,
        ),
        (
            "a daemon that refuses the announcement",
            end_of_input_ends_at_a_refusal_without_waiting_for_the_bound,
        ),
        (
            "a notification cut off by the bound",
            end_of_input_inside_a_message_is_a_failure,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// What an attachment failure reports: a broken stdout is a quiet detach, while a
/// daemon error or a line this build cannot read is a structured failure.
///
/// Every case owns its own sandbox and its own checked shutdown, so merging them
/// does not merge their fixtures.
#[test]
fn attach_failures_are_quiet_forwarded_or_local() {
    let cases: [Check; 3] = [
        (
            "a broken stdout pipe",
            attach_broken_stdout_pipe_detaches_quietly,
        ),
        (
            "a daemon error mid-stream",
            attach_mid_stream_error_is_structured_and_exits_nonzero,
        ),
        (
            "a non-conforming daemon line",
            attach_malformed_daemon_payload_is_a_local_failure,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// Replay is emitted before live bytes, raw stdout is exact, the ack is not
/// printed, and the attach parameters keep the caller's tail spelling.
fn attach_replays_then_streams_live_raw(case: &'static str) {
    let sandbox = Sandbox::new("attach-replay-live");
    let stand_in = AttachStandIn::start(&sandbox, |_index, request, mut writer, _reader, _log| {
        write_ack(&mut writer, &request.id, "front-lock", "serial:0");
        write_data(&mut writer, "front-lock", "serial:0", b"replay ");
        write_data(&mut writer, "front-lock", "serial:0", b"live");
        let _ = writer.shutdown(Shutdown::Write);
    });

    let output = sandbox.run(&[
        "channel",
        "attach",
        "burn",
        "--device",
        "front-lock",
        "--tail",
        "2M",
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: attach failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout, b"replay live",
        "{case}: replay precedes live bytes and the acknowledgement is not printed"
    );
    assert!(
        output.stderr.is_empty(),
        "{case}: a clean attach has no stderr"
    );

    let calls = stand_in.log().calls();
    assert_eq!(calls.len(), 1, "{case}: one attach request");
    assert_eq!(
        calls[0].method, METHOD_CHANNEL_ATTACH,
        "{case}: the request is `channel.attach`"
    );
    assert_eq!(
        calls[0].params,
        Some(json!({"dut": "front-lock", "channel": "burn", "tail": "2M"})),
        "{case}: the alias and original tail spelling are forwarded"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// Stdin is base64 `channel.input` notifications over raw bytes: no line ending
/// is appended locally, and the daemon's reply is rendered through the same
/// selected stdout mode.
fn attach_sends_stdin_without_adding_a_line_ending(case: &'static str) {
    let sandbox = Sandbox::new("attach-stdin-raw");
    let stand_in = AttachStandIn::start(
        &sandbox,
        move |index, request, mut writer, mut reader, log| {
            write_ack(&mut writer, &request.id, "front-lock", "serial:1");
            let input = read_input_exactly(&mut reader, &log, index, 5);
            assert_eq!(
                input, b"\x00\xff\nA\n",
                "{case}: stdin bytes are forwarded unchanged"
            );
            write_data(&mut writer, "front-lock", "serial:1", b"ok");
            let _ = writer.shutdown(Shutdown::Write);
        },
    );

    let mut child = sandbox
        .std_command()
        .args(["channel", "attach", "serial:1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("attach spawns");
    let mut stdin = child.stdin.take().expect("the child stdin");
    stdin
        .write_all(b"\x00\xff\nA\n")
        .and_then(|()| stdin.flush())
        .expect("write input");
    let output = child.wait_with_output().expect("attach output");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: attach failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout, b"ok",
        "{case}: stdin is not echoed or framed"
    );
    assert_eq!(
        stand_in.log().input_bytes(0),
        b"\x00\xff\nA\n",
        "{case}: one raw input sequence reached the stand-in"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A daemon that never closes after the announcement cannot hold the attachment: the
/// bounded wait ends it, and what was already read is delivered.
fn end_of_input_ends_after_the_bounded_wait(case: &'static str) {
    let sandbox = Sandbox::new("attach-input-end-bound");
    let _stand_in = AttachStandIn::start(
        &sandbox,
        move |index, request, mut writer, mut reader, log| {
            write_ack(&mut writer, &request.id, "front-lock", "serial:0");
            // Issued before the announcement, so it is already on its way while the
            // client waits for a close that never comes.
            write_data(&mut writer, "front-lock", "serial:0", b"issued");
            let input = read_input_exactly(&mut reader, &log, index, 3);
            assert_eq!(
                input, b"abc",
                "{case}: stdin reached the channel before the announcement"
            );
            // Holding the handler open keeps the stream alive: dropping it is what
            // would close the connection and end the attachment early.
            thread::sleep(Duration::from_secs(6));
        },
    );

    let mut child = sandbox
        .std_command()
        .args(["channel", "attach", "serial:0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("attach spawns");
    let mut stdin = child.stdin.take().expect("the child stdin");
    stdin.write_all(b"abc").expect("write input");
    drop(stdin);
    let started = Instant::now();
    let output = child.wait_with_output().expect("attach output");
    let elapsed = started.elapsed();

    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: the bound ends the attachment instead of waiting without one: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout, b"issued",
        "{case}: what was already read is delivered when the bound expires"
    );
    assert!(
        elapsed >= Duration::from_millis(1500),
        "{case}: the attachment waits for the daemon to close before the bound expires: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(10),
        "{case}: the bound ends the attachment rather than the daemon's own close: {elapsed:?}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// The announcement does not end the delivery on a socket either: bytes the daemon
/// issues after it are written to stdout, and the daemon's own close ends the
/// attachment.
fn end_of_input_waits_for_the_daemon_to_close(case: &'static str) {
    let sandbox = Sandbox::new("attach-input-end-close");
    let _stand_in = AttachStandIn::start(
        &sandbox,
        move |index, request, mut writer, mut reader, log| {
            write_ack(&mut writer, &request.id, "front-lock", "serial:0");
            let input = read_input_exactly(&mut reader, &log, index, 3);
            assert_eq!(
                input, b"abc",
                "{case}: stdin reached the channel before the announcement"
            );
            // Issued only once the client announced, so a client that stopped reading
            // when its own stdin ended would lose it.
            write_data(&mut writer, "front-lock", "serial:0", b"drained");
            // This is the daemon's close: the stand-in retains a cancellation handle on
            // the connection, so only an explicit shutdown of the write side ends the
            // peer's stream before teardown.
            let _ = writer.shutdown(Shutdown::Write);
        },
    );

    let mut child = sandbox
        .std_command()
        .args(["channel", "attach", "serial:0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("attach spawns");
    let mut stdin = child.stdin.take().expect("the child stdin");
    stdin.write_all(b"abc").expect("write input");
    drop(stdin);
    let started = Instant::now();
    let output = child.wait_with_output().expect("attach output");
    let elapsed = started.elapsed();
    // Proof for the log: with the daemon's own close ending the attachment, this is a
    // handful of milliseconds; a stream left open by the stand-in takes the 2s bound.
    println!(
        "attach ended {} ms after stdin closed; the daemon's close, not the bound, ends it",
        elapsed.as_millis()
    );

    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: the daemon's close ends the attachment cleanly: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout, b"drained",
        "{case}: bytes issued after the announcement are delivered"
    );
    assert!(
        elapsed < Duration::from_millis(1500),
        "{case}: the daemon's close ends the attachment instead of the bound: {elapsed:?}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A daemon that refuses the announcement ends the attachment at once: the bound only
/// covers a daemon that stays silent, so a mixed-version pair does not cost the user a
/// two-second wait on every attach.
fn end_of_input_ends_at_a_refusal_without_waiting_for_the_bound(case: &'static str) {
    let sandbox = Sandbox::new("attach-input-end-refused");
    let _stand_in = AttachStandIn::start(
        &sandbox,
        move |index, request, mut writer, mut reader, log| {
            write_ack(&mut writer, &request.id, "front-lock", "serial:0");
            // Issued before the announcement, so the refusal answers a completed
            // delivery.
            write_data(&mut writer, "front-lock", "serial:0", b"issued");
            let input = read_input_exactly(&mut reader, &log, index, 3);
            assert_eq!(
                input, b"abc",
                "{case}: stdin reached the channel before the announcement"
            );
            refuse_announcement(&mut writer);
            // Holding the stream open is what makes the refusal the only end the
            // attachment has: the client cannot be ending on a close.
            thread::sleep(Duration::from_secs(6));
        },
    );

    let mut child = sandbox
        .std_command()
        .args(["channel", "attach", "serial:0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("attach spawns");
    let mut stdin = child.stdin.take().expect("the child stdin");
    stdin.write_all(b"abc").expect("write input");
    drop(stdin);
    let started = Instant::now();
    let output = child.wait_with_output().expect("attach output");
    let elapsed = started.elapsed();

    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: a refusal of the announcement is not a failed command: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout, b"issued",
        "{case}: what was read before the refusal is delivered"
    );
    assert!(
        elapsed < Duration::from_millis(1500),
        "{case}: the refusal ends the attachment without waiting for the bound: {elapsed:?}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A daemon that breaks off a notification mid-frame is a failure, not a clean end: the
/// bound expires inside a message, so the attachment fails as `ipc-unavailable` instead of
/// exiting `0` with a dropped notification.
fn end_of_input_inside_a_message_is_a_failure(case: &'static str) {
    let sandbox = Sandbox::new("attach-input-end-mid-message");
    let _stand_in = AttachStandIn::start(
        &sandbox,
        move |index, request, mut writer, mut reader, log| {
            write_ack(&mut writer, &request.id, "front-lock", "serial:0");
            // Part of a `channel.data` notification and no newline: what a daemon that
            // broke mid-frame leaves behind.
            let partial = concat!(
                r#"{"jsonrpc":"2.0","method":"channel.data","params":{"dut":"front-lock","#,
                r#""channel":"serial:0","data":"a2VwdA"#,
            );
            let _ = writer.write_all(partial.as_bytes());
            let _ = writer.flush();
            let input = read_input_exactly(&mut reader, &log, index, 3);
            assert_eq!(
                input, b"abc",
                "{case}: stdin reached the channel before the announcement"
            );
            // Holding the handler open keeps the stream alive: only the client's own
            // bound can end the attachment, and it expires with half a line read.
            thread::sleep(Duration::from_secs(6));
        },
    );

    let mut child = sandbox
        .std_command()
        .args(["channel", "attach", "serial:0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("attach spawns");
    let mut stdin = child.stdin.take().expect("the child stdin");
    stdin.write_all(b"abc").expect("write input");
    drop(stdin);
    let started = Instant::now();
    let output = child.wait_with_output().expect("attach output");
    let elapsed = started.elapsed();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        matches!(output.status.code(), Some(code) if code != 0),
        "{case}: a bound that expires inside a message is a failure, not a clean end: code {:?} stdout {:?} stderr: {stderr}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        stderr.contains("ipc-unavailable"),
        "{case}: the failure is `ipc-unavailable`; stderr: {stderr}"
    );
    assert!(
        stderr.contains("broke off an attachment notification"),
        "{case}: the failure names the message that was cut off; stderr: {stderr}"
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a notification cut off by the bound is not half-delivered: {:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        elapsed >= Duration::from_millis(1500),
        "{case}: the bound is what ended the attachment: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(10),
        "{case}: the bound ends it instead of the wait: {elapsed:?}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// `--record` truncates its target and receives exactly the replay and live
/// bytes; stdin data is never recorded.
fn attach_record_truncates_and_keeps_received_bytes(case: &'static str) {
    let sandbox = Sandbox::new("attach-record-raw");
    let record = sandbox.root().join("capture.bin");
    std::fs::write(&record, b"old contents that must disappear").expect("a stale record");
    let _stand_in = AttachStandIn::start(&sandbox, |_index, request, mut writer, _reader, _log| {
        write_ack(&mut writer, &request.id, "front-lock", "serial:2");
        write_data(&mut writer, "front-lock", "serial:2", b"\x00replay");
        write_data(&mut writer, "front-lock", "serial:2", b"\xfflive");
        let _ = writer.shutdown(Shutdown::Write);
    });

    let record_text = record.to_str().expect("utf-8 path");
    let output = sandbox.run(&["channel", "attach", "serial:2", "--record", record_text]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: attach failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout, b"\x00replay\xfflive",
        "{case}: raw stdout carries exactly the received bytes"
    );
    assert_eq!(
        std::fs::read(&record).expect("the record file"),
        b"\x00replay\xfflive",
        "{case}: the stale contents are gone and only received bytes remain"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// JSON mode frames each daemon chunk as one exact JSONL object while the record
/// file stays raw binary.
fn attach_json_and_record_keep_stdout_and_file_apart(case: &'static str) {
    let sandbox = Sandbox::new("attach-json-record");
    let record = sandbox.root().join("capture.json.bin");
    std::fs::write(&record, b"stale").expect("a stale record");
    let _stand_in = AttachStandIn::start(&sandbox, |_index, request, mut writer, _reader, _log| {
        write_ack(&mut writer, &request.id, "front-lock", "serial:3");
        write_data(&mut writer, "front-lock", "serial:3", b"\x00\xff\n");
        write_data(&mut writer, "front-lock", "serial:3", b"tail");
        let _ = writer.shutdown(Shutdown::Write);
    });

    let record_text = record.to_str().expect("utf-8 path");
    let output = sandbox.run(&[
        "channel",
        "attach",
        "serial:3",
        "--json",
        "--record",
        record_text,
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: attach failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        parse_jsonl(&output.stdout),
        vec![
            json!({"dut": "front-lock", "channel": "serial:3", "data": "AP8K"}),
            json!({"dut": "front-lock", "channel": "serial:3", "data": "dGFpbA=="}),
        ],
        "{case}: one exact JSONL object per channel.data notification"
    );
    assert_eq!(
        std::fs::read(&record).expect("the record file"),
        b"\x00\xff\ntail",
        "{case}: JSON mode affects stdout only; the record is raw received bytes"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A record path that cannot be opened fails locally before any attach request.
#[test]
fn attach_unusable_record_fails_before_the_request() {
    let sandbox = Sandbox::new("attach-bad-record");
    let stand_in = AttachStandIn::start(&sandbox, |_index, request, mut writer, _reader, _log| {
        write_ack(&mut writer, &request.id, "front-lock", "serial:0");
        let _ = writer.shutdown(Shutdown::Write);
    });

    let missing = sandbox.root().join("no-such-dir").join("capture.bin");
    let missing_text = missing.to_str().expect("utf-8 path");
    let output = sandbox.run(&["channel", "attach", "serial:0", "--record", missing_text]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "an unusable record path must fail: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "stdout stays empty");
    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("internal"), "a local failure: {error}");
    assert!(
        error["message"]
            .as_str()
            .expect("a message")
            .contains("record file"),
        "the failure names the record file: {error}"
    );
    assert!(
        stand_in.log().calls().is_empty(),
        "the attach request is not sent when the record cannot be opened"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A broken stdout pipe detaches quietly with success; the stand-in sees the
/// connection close instead of waiting forever.
fn attach_broken_stdout_pipe_detaches_quietly(case: &'static str) {
    let sandbox = Sandbox::new("attach-broken-pipe");
    let _stand_in =
        AttachStandIn::start(&sandbox, |_index, request, mut writer, mut reader, _log| {
            write_ack(&mut writer, &request.id, "front-lock", "serial:0");
            write_data(&mut writer, "front-lock", "serial:0", b"unread");
            // Keep the daemon side open: only the client's broken pipe can close it.
            let mut line = String::new();
            while matches!(reader.read_line(&mut line), Ok(n) if n > 0) {
                line.clear();
            }
        });

    let mut child = sandbox
        .std_command()
        .args(["channel", "attach", "serial:0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("attach spawns");
    drop(child.stdout.take().expect("the child stdout"));
    let status = wait_for_exit(&mut child, Duration::from_secs(10)).ok();
    assert_eq!(
        status.and_then(|status| status.code()),
        Some(0),
        "{case}: a broken stdout pipe is a quiet detach: {:?}",
        status
    );
    let mut stderr = String::new();
    if let Some(mut handle) = child.stderr.take() {
        let _ = handle.read_to_string(&mut stderr);
    }
    assert!(
        stderr.is_empty(),
        "{case}: a broken pipe writes no diagnostic: {stderr}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A structured mid-stream failure is forwarded as-is after the data already
/// received, with a nonzero exit status.
fn attach_mid_stream_error_is_structured_and_exits_nonzero(case: &'static str) {
    let sandbox = Sandbox::new("attach-midstream-error");
    let _stand_in = AttachStandIn::start(&sandbox, |_index, request, mut writer, _reader, _log| {
        write_ack(&mut writer, &request.id, "front-lock", "serial:0");
        write_data(&mut writer, "front-lock", "serial:0", b"before");
        write_error(
            &mut writer,
            json!({
                "kind": "channel-client-too-slow",
                "message": "the attachment fell behind",
                "hint": "reattach with a smaller tail"
            }),
        );
        let _ = writer.shutdown(Shutdown::Write);
    });

    let mut child = sandbox
        .std_command()
        .args(["channel", "attach", "serial:0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("attach spawns");
    let _stdin = child.stdin.take();
    let output = child.wait_with_output().expect("attach output");
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a mid-stream error is a failure"
    );
    assert_eq!(
        output.stdout, b"before",
        "{case}: bytes before the error are kept"
    );
    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        json!("channel-client-too-slow"),
        "{case}: the daemon failure keeps its kind: {error}"
    );
    assert_eq!(
        error["message"],
        json!("the attachment fell behind"),
        "{case}: the daemon failure keeps its message: {error}"
    );
    assert_eq!(
        error["hint"],
        json!("reattach with a smaller tail"),
        "{case}: the daemon failure keeps its hint: {error}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A non-conforming daemon line becomes a local structured failure rather than
/// being printed as if it were channel data.
fn attach_malformed_daemon_payload_is_a_local_failure(case: &'static str) {
    let sandbox = Sandbox::new("attach-malformed-payload");
    let _stand_in = AttachStandIn::start(&sandbox, |_index, request, mut writer, _reader, _log| {
        write_ack(&mut writer, &request.id, "front-lock", "serial:0");
        write_json(
            &mut writer,
            &json!({
                "jsonrpc": JSONRPC_VERSION,
                "method": hand_contracts::NOTIFICATION_CHANNEL_DATA,
                "params": {"dut": "front-lock", "channel": "serial:0"}
            }),
        );
        let _ = writer.shutdown(Shutdown::Write);
    });

    let output = sandbox.run(&["channel", "attach", "serial:0"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a malformed payload is a failure"
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: nothing is printed as channel data"
    );
    let error = stderr_json(&output);
    assert_eq!(
        error["kind"],
        json!("ipc-unavailable"),
        "{case}: the non-conforming line is a local failure: {error}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A lease pause keeps the attachment, its stdout payloads and its recording: the
/// CLI prints one progress line per phase plus one input warning, keeps stdin raw,
/// never repeats refused input, and never asks for a second attachment.
#[test]
fn lease_progress_keeps_the_attachment_recording_and_payloads() {
    let sandbox = Sandbox::new("attach-lease-cycle");
    let record = sandbox.root().join("capture.bin");
    std::fs::write(&record, b"stale").expect("a stale record");
    let stages = Stages::new();
    let handler_stages = Arc::clone(&stages);
    let stand_in = AttachStandIn::start(
        &sandbox,
        move |index, request, mut writer, mut reader, log| {
            write_ack(&mut writer, &request.id, "front-lock", "serial:0");
            write_data(&mut writer, "front-lock", "serial:0", b"replay ");
            handler_stages.reach(1);
            assert_eq!(
                read_input_exactly(&mut reader, &log, index, 5),
                b"early",
                "input before the pause reaches the channel"
            );
            write_lease(
                &mut writer,
                "front-lock",
                "serial:0",
                "lent",
                Some("download"),
            );
            handler_stages.reach(2);
            assert_eq!(read_input_exactly(&mut reader, &log, index, 5), b"late\n");
            write_input_refused(&mut writer, "front-lock", "serial:0");
            write_lease(&mut writer, "front-lock", "serial:0", "released", None);
            handler_stages.reach(3);
            assert_eq!(read_input_exactly(&mut reader, &log, index, 5), b"wait\n");
            write_input_refused(&mut writer, "front-lock", "serial:0");
            std::thread::sleep(Duration::from_millis(150));
            write_lease(&mut writer, "front-lock", "serial:0", "resumed", None);
            handler_stages.reach(4);
            assert_eq!(
                read_input_exactly(&mut reader, &log, index, 5),
                b"fresh",
                "input after recovery reaches the channel again"
            );
            write_data(&mut writer, "front-lock", "serial:0", b"after");
            let _ = writer.shutdown(Shutdown::Write);
        },
    );

    let record_text = record.to_str().expect("utf-8 path");
    let mut child = sandbox
        .std_command()
        .args([
            "channel",
            "attach",
            "serial:0",
            "--tail",
            "all",
            "--record",
            record_text,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("attach spawns");
    let mut stdin = child.stdin.take().expect("the child stdin");
    stages.wait_for(1);
    type_bytes(&mut stdin, b"early");
    stages.wait_for(2);
    type_bytes(&mut stdin, b"late\n");
    stages.wait_for(3);
    type_bytes(&mut stdin, b"wait\n");
    stages.wait_for(4);
    type_bytes(&mut stdin, b"fresh");
    drop(stdin);
    let output = child.wait_with_output().expect("attach output");
    assert_eq!(
        output.status.code(),
        Some(0),
        "the pause is not a failure: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout, b"replay after",
        "stdout carries replay and recovery bytes only"
    );
    assert_eq!(
        std::fs::read(&record).expect("the record file"),
        b"replay after",
        "the record spans the pause and holds no progress text"
    );
    assert_eq!(
        progress_messages(&output.stderr),
        vec![
            "serial:0 lent to download; waiting for the lease to end (Ctrl-A Ctrl-C detaches)",
            "serial:0 input was not sent while the channel is unavailable; discarded input will not be replayed",
            "serial:0 lease ended; waiting for capture to resume automatically",
            "serial:0 capture resumed",
        ],
        "one progress line per phase and one warning for the pause"
    );
    assert_eq!(
        stand_in.log().input_bytes(0),
        b"earlylate\nwait\nfresh",
        "every stdin byte reached the daemon exactly once, refused ones included"
    );
    let calls = stand_in.log().calls();
    assert_eq!(
        calls.len(),
        1,
        "a pause never issues a second attach: {:?}",
        calls
            .iter()
            .map(|call| call.method.clone())
            .collect::<Vec<_>>()
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// JSON mode keeps its three-field framing across a pause: progress goes to
/// stderr only.
#[test]
fn lease_notices_stay_off_json_stdout() {
    let sandbox = Sandbox::new("attach-lease-json");
    let _stand_in = AttachStandIn::start(&sandbox, |_index, request, mut writer, _reader, _log| {
        write_ack(&mut writer, &request.id, "front-lock", "serial:3");
        write_lease(
            &mut writer,
            "front-lock",
            "serial:3",
            "lent",
            Some("burn-tool"),
        );
        write_data(&mut writer, "front-lock", "serial:3", b"\x00\xff");
        write_lease(&mut writer, "front-lock", "serial:3", "released", None);
        write_lease(&mut writer, "front-lock", "serial:3", "resumed", None);
        let _ = writer.shutdown(Shutdown::Write);
    });

    let output = sandbox.run(&["channel", "attach", "serial:3", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "attach failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        parse_jsonl(&output.stdout),
        vec![json!({"dut": "front-lock", "channel": "serial:3", "data": "AP8="})],
        "stdout holds only the existing three-field data objects"
    );
    assert_eq!(
        progress_messages(&output.stderr),
        vec![
            "serial:3 lent to burn-tool; waiting for the lease to end (Ctrl-A Ctrl-C detaches)",
            "serial:3 lease ended; waiting for capture to resume automatically",
            "serial:3 capture resumed",
        ],
        "JSON framing does not change the progress lines"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// Refused input warns once per continuous pause, and only proven recovery or
/// live data after a rolled-back reservation clears the suppression.
#[test]
fn refused_input_warns_once_per_pause_and_resets_on_recovery() {
    let sandbox = Sandbox::new("attach-lease-warn");
    let _stand_in = AttachStandIn::start(&sandbox, |_index, request, mut writer, _reader, _log| {
        write_ack(&mut writer, &request.id, "front-lock", "serial:0");
        write_input_refused(&mut writer, "front-lock", "serial:0");
        write_data(&mut writer, "front-lock", "serial:0", b"a");
        write_input_refused(&mut writer, "front-lock", "serial:0");
        write_lease(&mut writer, "front-lock", "serial:0", "lent", Some("tool"));
        write_input_refused(&mut writer, "front-lock", "serial:0");
        write_lease(&mut writer, "front-lock", "serial:0", "resumed", None);
        write_lease(&mut writer, "front-lock", "serial:0", "lent", Some("tool"));
        write_input_refused(&mut writer, "front-lock", "serial:0");
        write_lease(&mut writer, "front-lock", "serial:0", "released", None);
        write_input_refused(&mut writer, "front-lock", "serial:0");
        write_lease(&mut writer, "front-lock", "serial:0", "resumed", None);
        let _ = writer.shutdown(Shutdown::Write);
    });

    let output = sandbox.run(&["channel", "attach", "serial:0"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "no refusal above is terminal: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"a", "only captured bytes reach stdout");
    let warning = "serial:0 input was not sent while the channel is unavailable; discarded input will not be replayed";
    let lent = "serial:0 lent to tool; waiting for the lease to end (Ctrl-A Ctrl-C detaches)";
    let released = "serial:0 lease ended; waiting for capture to resume automatically";
    let resumed = "serial:0 capture resumed";
    assert_eq!(
        progress_messages(&output.stderr),
        vec![warning, warning, lent, resumed, lent, warning, released, resumed],
        "one warning per pause, suppressed while it continues"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// An end of input while paused drains what was already issued instead of waiting
/// for the lease to end.
#[test]
fn input_end_drains_a_paused_attachment_without_waiting_for_the_lease() {
    let sandbox = Sandbox::new("attach-lease-eof");
    let _stand_in =
        AttachStandIn::start(&sandbox, |_index, request, mut writer, mut reader, _log| {
            write_ack(&mut writer, &request.id, "front-lock", "serial:0");
            let request = read_value(&mut reader).expect("the end of input");
            assert_eq!(
                request.get("method").and_then(Value::as_str),
                Some(NOTIFICATION_CHANNEL_INPUT_END),
                "the client announces its end of input"
            );
            write_data(&mut writer, "front-lock", "serial:0", b"kept");
            write_lease(&mut writer, "front-lock", "serial:0", "lent", Some("tool"));
            let _ = writer.shutdown(Shutdown::Write);
        });

    let mut child = sandbox
        .std_command()
        .args(["channel", "attach", "serial:0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("attach spawns");
    drop(child.stdin.take());
    let output = child.wait_with_output().expect("attach output");
    assert_eq!(
        output.status.code(),
        Some(0),
        "an end of input ends a paused attachment: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout, b"kept",
        "issued bytes are drained before the close"
    );
    assert_eq!(
        progress_messages(&output.stderr),
        vec!["serial:0 lent to tool; waiting for the lease to end (Ctrl-A Ctrl-C detaches)"],
        "the drained notice is printed once"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A structured error is terminal even inside a pause: one that arrives while the
/// channel is lent, or while it is recovering, is printed as the existing
/// structured failure and the command exits non-zero.
#[test]
fn a_terminal_error_during_a_pause_still_fails() {
    for (case, phase) in [("while lent", "lent"), ("while recovering", "released")] {
        let sandbox = Sandbox::new("attach-lease-terminal");
        let _stand_in = AttachStandIn::start(
            &sandbox,
            move |_index, request, mut writer, _reader, _log| {
                write_ack(&mut writer, &request.id, "front-lock", "serial:0");
                if phase == "lent" {
                    write_lease(
                        &mut writer,
                        "front-lock",
                        "serial:0",
                        "lent",
                        Some("download"),
                    );
                } else {
                    write_lease(&mut writer, "front-lock", "serial:0", "released", None);
                }
                write_error(
                    &mut writer,
                    json!({
                        "kind": "channel-offline",
                        "message": "the channel binding ended, so the attachment is closed"
                    }),
                );
                let _ = writer.shutdown(Shutdown::Write);
            },
        );

        let output = sandbox.run(&["channel", "attach", "serial:0"]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{case}: a structured error during a pause is terminal: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case}: no byte is invented for the failure"
        );
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        let mut lines: Vec<&str> = stderr.lines().collect();
        let failure = lines.pop().expect("the structured failure line");
        for line in lines {
            progress_text(line);
        }
        let error: Value = serde_json::from_str(failure)
            .unwrap_or_else(|error| panic!("{case}: one JSON error object: {error}"));
        assert_eq!(error["kind"], json!("channel-offline"), "{case}: {error}");
        assert_eq!(
            error["message"],
            json!("the channel binding ended, so the attachment is closed"),
            "{case}: {error}"
        );
        sandbox.shutdown().expect("checked test cleanup");
    }
}

/// Closing one attachment leaves another client's independent stream intact.
#[test]
fn attach_clients_detach_independently() {
    let sandbox = Sandbox::new("attach-two-clients");
    let closed = Arc::new((Mutex::new([false; 2]), Condvar::new()));
    let thread_closed = Arc::clone(&closed);
    let _stand_in = AttachStandIn::start(
        &sandbox,
        move |index, request, mut writer, mut reader, _log| {
            write_ack(&mut writer, &request.id, "front-lock", "serial:0");
            write_data(&mut writer, "front-lock", "serial:0", b"A");
            if index == 0 {
                let mut line = String::new();
                while matches!(reader.read_line(&mut line), Ok(n) if n > 0) {
                    line.clear();
                }
                let (lock, wake) = &*thread_closed;
                lock.lock().expect("an unpoisoned close flag")[0] = true;
                wake.notify_all();
            } else {
                let (lock, wake) = &*thread_closed;
                let guard = lock.lock().expect("an unpoisoned close flag");
                let _guard = wake
                    .wait_timeout_while(guard, Duration::from_secs(10), |closed| !closed[0])
                    .expect("a close wait");
                drop(_guard);
                write_data(&mut writer, "front-lock", "serial:0", b"B");
                let _ = writer.shutdown(Shutdown::Write);
            }
        },
    );

    let mut first = sandbox
        .std_command()
        .args(["channel", "attach", "serial:0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("first attach spawns");
    let mut first_stdout = first.stdout.take().expect("first stdout");
    let mut first_byte = [0_u8; 1];
    first_stdout
        .read_exact(&mut first_byte)
        .expect("the first client receives A");
    assert_eq!(first_byte, *b"A");

    let mut second = sandbox
        .std_command()
        .args(["channel", "attach", "serial:0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("second attach spawns");
    let mut second_stdout = second.stdout.take().expect("second stdout");
    let mut second_byte = [0_u8; 1];
    second_stdout
        .read_exact(&mut second_byte)
        .expect("the second client receives A");
    assert_eq!(second_byte, *b"A");

    first.kill().expect("the first client can be killed");
    first.wait().expect("the first client exits");

    second_stdout
        .read_exact(&mut second_byte)
        .expect("the second client keeps receiving after the first detaches");
    assert_eq!(second_byte, *b"B");
    let status = wait_for_exit(&mut second, Duration::from_secs(10)).ok();
    assert_eq!(
        status.and_then(|status| status.code()),
        Some(0),
        "the second attachment closes normally"
    );
    sandbox.shutdown().expect("checked test cleanup");
}
