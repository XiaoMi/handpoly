//! The Windows attachment's integration tests: `channel attach` against a tokio
//! named-pipe stand-in, proving that end of stdin is announced, that the delivery the
//! daemon already granted survives the announcement, that a daemon which refuses the
//! announcement or never closes cannot hold the attachment, and that the daemon's own
//! close ends it promptly.
//!
//! The stand-in answers `daemon.status` so the CLI's lazy-start probe finds a daemon,
//! then serves one attachment and scripts its own half of the drain. Nothing here
//! reaches a console: the child's stdin is a pipe, which is the case the announcement
//! exists for.

#![cfg(windows)]

use std::io::Write;
use std::pin::Pin;
use std::process::{ExitStatus, Stdio};

mod common;
use common::{Child, Command};
use std::time::{Duration, Instant};

use hand_contracts::{
    ChannelData, ChannelInputParams, INVALID_REQUEST, JSONRPC_VERSION, METHOD_CHANNEL_ATTACH,
    METHOD_DAEMON_STATUS, NOTIFICATION_CHANNEL_DATA, NOTIFICATION_CHANNEL_INPUT,
    NOTIFICATION_CHANNEL_INPUT_END,
};
use hand_daemon::Endpoint;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

/// The bytes stdin delivers: arbitrary data including `0x01`, a newline and bytes
/// that are not UTF-8, so "unchanged" is a byte-for-byte claim.
const INPUT: &[u8] = b"\x00\x01\xff\nA\n";

/// How long the whole exchange may take before a test calls it a hang. The
/// attachment must end by itself; a client that waits for the daemon to hang up
/// would sit here until this fires.
const DEADLINE: Duration = Duration::from_secs(20);

/// The client's own bound after the announcement, read generously: the point is that
/// it ends the attachment well before the deadline, not that it is exactly two
/// seconds.
const BOUND_WITH_SLACK: Duration = Duration::from_secs(10);

/// What "the daemon ended it" means: fewer than this many milliseconds is the
/// daemon's close or its refusal, more is the client's own two-second bound. Sitting
/// under the bound is what lets a case tell the two apart instead of accepting
/// whichever came first.
const PROMPT: Duration = Duration::from_millis(1500);

/// How long the stand-in keeps its own runtime alive after it closes the connection.
///
/// A pipe's handle is released through the runtime that opened it, so a stand-in that
/// stopped the instant its script returned would leave the client waiting for a close
/// the platform had not been told to make yet - a property of this harness, not of the
/// client. Closing and then letting the script live for this long is what makes the
/// close a fact the other end can observe.
const CLOSE_GRACE: Duration = Duration::from_millis(50);

/// The stand-in's half of one attachment, boxed so each case can script it.
type Script<R> = Pin<Box<dyn std::future::Future<Output = std::io::Result<R>>>>;

/// What one attach run produced.
struct Run<R> {
    code: Option<i32>,
    served: R,
    elapsed: Duration,
    stdout: Vec<u8>,
    stderr: String,
}

/// The binary under test, built by cargo for this integration test.
fn hand() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hand"))
}

/// A state directory of its own: the pipe name is derived from it, so no other
/// test's daemon or stand-in can answer this one.
struct State {
    life: common::lifecycle::Lifecycle,
}

impl State {
    fn new(name: &str) -> Self {
        let path = common::scratch_root(&format!("windows-attach-{name}"));
        let lock = hand_daemon::lock_path().expect("the daemon lock path");
        let life = common::lifecycle::Lifecycle::new(path, lock);
        let mut stop = hand();
        stop.args(["daemon", "stop", "--json"]);
        let (guard, fresh) = life.take_slot();
        if fresh {
            common::lifecycle::takeover_stop(&mut stop);
        }
        life.hold_slot(guard);
        Self { life }
    }

    /// Point `command` at this test's working directory and nothing else.
    fn apply(&self, command: &mut Command) {
        command.owned_by(self.life.owners.clone());
    }
}

impl State {
    fn shutdown(&self) -> std::io::Result<()> {
        let mut stop = hand();
        self.apply(&mut stop);
        stop.args(["daemon", "stop", "--json"]);
        let mut status = hand();
        self.apply(&mut status);
        status.args(["daemon", "status", "--json"]);
        self.life.shutdown(stop, status)
    }
}

/// Run `channel attach` with `input` on stdin and stdin closed straight after, while
/// `serve` drives the probe and the attachment. A case that has to hold the connection
/// open past the client's own bound keeps it open inside `serve` and closes it there
/// once the client has left, which is why the returned value carries the case's result
/// and no pipe.
///
/// Every case owns one state directory and its checked shutdown here, so a merged
/// test still tears down each case's daemon artifacts before the next case starts.
fn attach_against<R>(
    name: &str,
    input: &[u8],
    serve: impl FnOnce(NamedPipeServer, NamedPipeServer) -> Script<R>,
) -> Run<R> {
    let state = State::new(name);
    let endpoint = Endpoint::resolve().expect("the endpoint of the daemon slot");
    let pipe = endpoint.socket_path().to_string_lossy().into_owned();

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime for the stand-in");
    // Both instances exist before the CLI starts: the probe must find a daemon
    // rather than spawn one.
    let (probe_instance, attach_instance) = {
        let _entered = runtime.enter();
        let probe = ServerOptions::new()
            .first_pipe_instance(true)
            .create(&pipe)
            .expect("the first pipe instance");
        let attach = ServerOptions::new()
            .create(&pipe)
            .expect("the second pipe instance");
        (probe, attach)
    };

    let mut command = hand();
    command.deadline(Instant::now() + DEADLINE);
    command
        .args(["channel", "attach", "serial:0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    state.apply(&mut command);
    let mut child = command.spawn().expect("the hand binary runs");

    let mut stdin = child.stdin.take().expect("piped stdin");
    stdin.write_all(input).expect("stdin bytes are accepted");
    // End of stdin is the condition under test.
    drop(stdin);
    let started = Instant::now();
    let deadline = tokio::time::Instant::from_std(child.execution_deadline());
    let served = runtime.block_on(async move {
        tokio::time::timeout_at(deadline, serve(probe_instance, attach_instance)).await
    });
    let served = match served {
        Ok(Ok(served)) => served,
        Ok(Err(error)) => {
            let _ = child.kill();
            panic!("the stand-in failed: {error}");
        }
        Err(_elapsed) => {
            let _ = child.kill();
            let (_, stderr) = capture(&mut child);
            panic!("the stand-in did not finish within {DEADLINE:?}; stderr: {stderr}");
        }
    };

    let status = wait_for_exit(&mut child, DEADLINE);
    let elapsed = started.elapsed();
    let (stdout, stderr) = capture(&mut child);
    common::end_stand_in(runtime);
    state.shutdown().expect("checked attach cleanup");
    Run {
        code: status.and_then(|status| status.code()),
        served,
        elapsed,
        stdout,
        stderr,
    }
}

/// A daemon that answers the announcement ends the attachment itself: end of stdin
/// detaches cleanly, and bytes it issues after the announcement are still delivered
/// before its close.
#[test]
fn a_daemon_that_closes_ends_the_attachment() {
    // A daemon that knows the announcement answers by closing: the attach is a clean
    // detach, not an IPC failure.
    let run = attach_against("stdin-eof", INPUT, |probe, attach| {
        Box::pin(async move {
            answer_probe(probe).await?;
            let (mut reader, _writer) = accept_attachment(attach).await?;
            let received = collect_input(&mut reader).await?;
            // A daemon that knows the announcement answers by closing.
            close(reader, _writer).await;
            Ok(received)
        })
    });
    assert_eq!(
        run.code,
        Some(0),
        "end of stdin is a clean detach, not an IPC failure; stderr: {}",
        run.stderr
    );
    assert_eq!(
        run.served, INPUT,
        "the channel received stdin byte for byte"
    );
    assert!(
        run.stdout.is_empty(),
        "nothing was issued, so nothing is printed: {:?}",
        String::from_utf8_lossy(&run.stdout)
    );
    assert!(
        run.stderr.is_empty(),
        "a clean attach has no stderr: {}",
        run.stderr
    );

    // The announcement does not end the delivery: bytes the daemon issues after it
    // are written to stdout before the daemon closes.
    let run = attach_against("stdin-drain", INPUT, |probe, attach| {
        Box::pin(async move {
            answer_probe(probe).await?;
            let (mut reader, mut writer) = accept_attachment(attach).await?;
            let received = collect_input(&mut reader).await?;
            // Issued after the announcement, so a client that stopped reading when its
            // own stdin ended would lose it.
            write_data(&mut writer, b"drained").await?;
            close(reader, writer).await;
            Ok(received)
        })
    });
    assert_eq!(
        run.code,
        Some(0),
        "the drain ends cleanly; stderr: {}",
        run.stderr
    );
    assert_eq!(run.served, INPUT, "stdin still reached the channel");
    assert_eq!(
        run.stdout, b"drained",
        "bytes issued after the announcement are delivered"
    );
    assert!(
        run.elapsed < PROMPT,
        "the daemon's close ends the attachment instead of the bound: {:?} stderr: {}",
        run.elapsed,
        run.stderr
    );
}

/// A lease pause ends when the client's own stdin does: the announcement drains what
/// was already issued without waiting for the lease to end, and the phases are
/// rendered as timestamped progress.
#[test]
fn a_pause_does_not_hold_the_attachment() {
    let run = attach_against("stdin-lease", INPUT, |probe, attach| {
        Box::pin(async move {
            answer_probe(probe).await?;
            let (mut reader, mut writer) = accept_attachment(attach).await?;
            write_lease(&mut writer, "lent", Some("download")).await?;
            let received = collect_input(&mut reader).await?;
            write_input_refused(&mut writer).await?;
            write_data(&mut writer, b"drained").await?;
            write_lease(&mut writer, "released", None).await?;
            write_input_refused(&mut writer).await?;
            write_lease(&mut writer, "resumed", None).await?;
            close(reader, writer).await;
            Ok(received)
        })
    });
    assert_eq!(
        run.code,
        Some(0),
        "a pause is not a failure; stderr: {}",
        run.stderr
    );
    assert_eq!(run.served, INPUT, "stdin still reached the channel");
    assert_eq!(
        run.stdout, b"drained",
        "bytes issued after the announcement are delivered"
    );
    assert!(
        run.stderr.contains("serial:0 lent to download")
            && run.stderr.contains("serial:0 lease ended")
            && run.stderr.contains("serial:0 capture resumed"),
        "one timestamped line per phase: {}",
        run.stderr
    );
    assert_eq!(
        run.stderr
            .lines()
            .filter(|line| line.contains("input was not sent"))
            .count(),
        1,
        "a refusal is warned about once per pause: {}",
        run.stderr
    );
    assert_eq!(
        run.stderr.lines().count(),
        4,
        "three progress lines and one warning: {}",
        run.stderr
    );
    assert!(
        run.elapsed < PROMPT,
        "the daemon's close ends the paused attachment instead of the bound: {:?}",
        run.elapsed
    );
}

/// A daemon that neither answers nor closes cannot hold the attachment: a refusal
/// ends it on the refusal, a silent daemon ends it on the client's own bound, and a
/// message cut off by that bound is a failure rather than a clean end.
#[test]
fn a_daemon_that_neither_answers_nor_closes_cannot_hold_the_attachment() {
    // A daemon that does not know the announcement refuses it and keeps the
    // connection open: a mixed-version pair cannot cost a two-second wait per attach.
    let run = attach_against("stdin-refused", INPUT, |probe, attach| {
        Box::pin(async move {
            answer_probe(probe).await?;
            let (mut reader, mut writer) = accept_attachment(attach).await?;
            // Issued before the announcement, so the refusal is answered only once
            // the delivery is complete.
            write_data(&mut writer, b"issued").await?;
            let received = collect_input(&mut reader).await?;
            refuse_announcement(&mut writer).await?;
            // The connection stays open until the client leaves it, so the refusal - not
            // a close - is what ended the attachment.
            until_the_client_leaves(&mut reader).await;
            close(reader, writer).await;
            Ok(received)
        })
    });
    assert_eq!(
        run.code,
        Some(0),
        "a refusal of the announcement is not a failed command; stderr: {}",
        run.stderr
    );
    assert_eq!(run.served, INPUT, "stdin still reached the channel");
    assert_eq!(
        run.stdout, b"issued",
        "what was read before the refusal is delivered"
    );
    assert!(
        run.elapsed < PROMPT,
        "the refusal ends the attachment without waiting for the bound: {:?}",
        run.elapsed
    );

    // A daemon that neither answers nor closes cannot hold the attachment: the
    // bounded wait ends it, and what was already read is delivered.
    let run = attach_against("stdin-bound", INPUT, |probe, attach| {
        Box::pin(async move {
            answer_probe(probe).await?;
            let (mut reader, mut writer) = accept_attachment(attach).await?;
            // Issued before the announcement, so it is already on its way while the
            // client waits for the close that never comes.
            write_data(&mut writer, b"issued").await?;
            let received = collect_input(&mut reader).await?;
            // Both halves stay open until the client's own bound ends it, so the bound -
            // not a close - is what ended the attachment.
            until_the_client_leaves(&mut reader).await;
            close(reader, writer).await;
            Ok(received)
        })
    });
    assert_eq!(
        run.code,
        Some(0),
        "the bound ends the attachment cleanly; stderr: {}",
        run.stderr
    );
    assert_eq!(
        run.served, INPUT,
        "stdin still reached the channel before the bound"
    );
    assert_eq!(
        run.stdout, b"issued",
        "what was already read is delivered when the bound expires"
    );
    assert!(
        run.elapsed >= Duration::from_millis(1500),
        "the attachment waits for the daemon to close before the bound expires: {:?}",
        run.elapsed
    );
    assert!(
        run.elapsed < BOUND_WITH_SLACK,
        "the bound ends the attachment instead of the deadline: {:?}",
        run.elapsed
    );

    // A daemon that breaks off a notification mid-frame is a failure, not a clean
    // end: the bound expires inside a message.
    let run = attach_against("stdin-mid-message", INPUT, |probe, attach| {
        Box::pin(async move {
            answer_probe(probe).await?;
            let (mut reader, mut writer) = accept_attachment(attach).await?;
            // Part of a `channel.data` notification and no newline: what a daemon that
            // broke mid-frame leaves behind.
            let partial = concat!(
                r#"{"jsonrpc":"2.0","method":"channel.data","params":{"dut":"front-lock","#,
                r#""channel":"serial:0","data":"a2VwdA"#,
            );
            writer.write_all(partial.as_bytes()).await?;
            writer.flush().await?;
            let received = collect_input(&mut reader).await?;
            // Both halves stay open until the client's own bound ends it, so the bound -
            // not a close - is what expired inside the message.
            until_the_client_leaves(&mut reader).await;
            close(reader, writer).await;
            Ok(received)
        })
    });
    assert_eq!(run.served, INPUT, "stdin still reached the channel");
    assert!(
        matches!(run.code, Some(code) if code != 0),
        "a bound that expires inside a message is a failure, not a clean end: code {:?} stdout {:?} stderr: {}",
        run.code,
        String::from_utf8_lossy(&run.stdout),
        run.stderr
    );
    assert!(
        run.stderr.contains("ipc-unavailable"),
        "the failure is `ipc-unavailable`; stderr: {}",
        run.stderr
    );
    assert!(
        run.stderr.contains("broke off an attachment notification"),
        "the failure names the message that was cut off; stderr: {}",
        run.stderr
    );
    assert!(
        run.stdout.is_empty(),
        "a notification cut off by the bound is not half-delivered: {:?}",
        String::from_utf8_lossy(&run.stdout)
    );
    assert!(
        run.elapsed >= Duration::from_millis(1500),
        "the bound is what ended the attachment: {:?} stderr: {}",
        run.elapsed,
        run.stderr
    );
    assert!(
        run.elapsed < BOUND_WITH_SLACK,
        "the bound ends it instead of the deadline: {:?}",
        run.elapsed
    );
}

/// Close the stand-in's end of the attachment, the way a daemon does once it has
/// finished the delivery, and keep its runtime alive long enough to act on it.
async fn close<R, W>(reader: R, writer: W) {
    drop(reader);
    drop(writer);
    tokio::time::sleep(CLOSE_GRACE).await;
}

/// Wait for the client to leave the connection instead of leaving it first.
///
/// A case that proves the client ends the attachment on its own has to keep the
/// connection open until the client itself is gone: a close that arrives first would
/// explain the same exit. The client takes its handle with it when the process ends, so
/// the wait is every read until the connection has nothing more to deliver - anything the
/// client still says on its way out is read and discarded rather than answered, so no
/// single trailing line can end the wait early.
async fn until_the_client_leaves(lines: &mut BufReader<ReadHalf<NamedPipeServer>>) {
    loop {
        let mut line = String::new();
        match lines.read_line(&mut line).await {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
    }
}

/// Answer the lazy-start probe: the CLI only proceeds when a daemon answers.
async fn answer_probe(probe_instance: NamedPipeServer) -> std::io::Result<()> {
    probe_instance.connect().await?;
    let (probe_read, mut probe_write) = tokio::io::split(probe_instance);
    let mut probe = BufReader::new(probe_read);
    let request = read_request(&mut probe).await?;
    assert_eq!(
        request["method"],
        json!(METHOD_DAEMON_STATUS),
        "the first request is the daemon probe: {request}"
    );
    write_json(
        &mut probe_write,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": request["id"],
            "result": {
                "running": true,
                "pid": 4242,
                "started_at": "2026-01-01T00:00:00Z",
                "endpoint": "\\\\.\\pipe\\hand-stand-in",
                "protocol": 1,
                "connections": 1
            }
        }),
    )
    .await
}

/// Accept the attachment connection and acknowledge `channel.attach`.
async fn accept_attachment(
    attach_instance: NamedPipeServer,
) -> std::io::Result<(
    BufReader<ReadHalf<NamedPipeServer>>,
    WriteHalf<NamedPipeServer>,
)> {
    attach_instance.connect().await?;
    let (attach_read, mut attach_write) = tokio::io::split(attach_instance);
    let mut reader = BufReader::new(attach_read);
    let request = read_request(&mut reader).await?;
    assert_eq!(
        request["method"],
        json!(METHOD_CHANNEL_ATTACH),
        "the second connection is the attachment: {request}"
    );
    write_json(
        &mut attach_write,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": request["id"],
            "result": {"dut": "front-lock", "channel": "serial:0"}
        }),
    )
    .await?;
    Ok((reader, attach_write))
}

/// Collect `channel.input` bytes until the client announces end of input.
async fn collect_input(
    lines: &mut BufReader<ReadHalf<NamedPipeServer>>,
) -> std::io::Result<Vec<u8>> {
    let mut received = Vec::new();
    loop {
        let value = read_request(lines).await?;
        match value["method"].as_str() {
            Some(NOTIFICATION_CHANNEL_INPUT) => {
                let params: ChannelInputParams = serde_json::from_value(value["params"].clone())
                    .unwrap_or_else(|error| {
                        panic!("an input notification this test can read: {error}")
                    });
                let bytes = params
                    .data
                    .decode()
                    .unwrap_or_else(|| panic!("input data is base64: {}", params.data.as_str()));
                received.extend(bytes);
            }
            Some(NOTIFICATION_CHANNEL_INPUT_END) => {
                assert!(
                    value.get("params").is_none_or(Value::is_null),
                    "the announcement carries no parameters: {value}"
                );
                return Ok(received);
            }
            other => panic!("the client sent {other:?} on the attachment connection: {value}"),
        }
    }
}

/// Answer the announcement the way a daemon that predates it does: `invalid-request`,
/// with the connection left open for the client to close itself.
async fn refuse_announcement(writer: &mut WriteHalf<NamedPipeServer>) -> std::io::Result<()> {
    write_json(
        writer,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": null,
            "error": {
                "code": INVALID_REQUEST,
                "message": format!("unknown method `{NOTIFICATION_CHANNEL_INPUT_END}`")
            }
        }),
    )
    .await
}

/// Write one `channel.data` notification and flush it.
async fn write_data(writer: &mut WriteHalf<NamedPipeServer>, bytes: &[u8]) -> std::io::Result<()> {
    write_json(
        writer,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "method": NOTIFICATION_CHANNEL_DATA,
            "params": {
                "dut": "front-lock",
                "channel": "serial:0",
                "data": ChannelData::from_bytes(bytes).as_str()
            }
        }),
    )
    .await
}

/// One `channel.lease` notice with exactly the members its phase carries.
async fn write_lease(
    writer: &mut WriteHalf<NamedPipeServer>,
    phase: &str,
    holder: Option<&str>,
) -> std::io::Result<()> {
    let mut params = json!({"dut": "front-lock", "channel": "serial:0", "phase": phase});
    if let Some(holder) = holder {
        params["holder"] = json!(holder);
    }
    write_json(
        writer,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "method": hand_contracts::NOTIFICATION_CHANNEL_LEASE,
            "params": params,
        }),
    )
    .await
}

/// One id-less `channel.inputRefused` notification naming the attachment.
async fn write_input_refused(writer: &mut WriteHalf<NamedPipeServer>) -> std::io::Result<()> {
    write_json(
        writer,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "method": hand_contracts::NOTIFICATION_CHANNEL_INPUT_REFUSED,
            "params": {"dut": "front-lock", "channel": "serial:0"},
        }),
    )
    .await
}

/// Read one JSON-RPC line, failing when the connection ends first.
async fn read_request(lines: &mut BufReader<ReadHalf<NamedPipeServer>>) -> std::io::Result<Value> {
    let mut line = String::new();
    let read = lines.read_line(&mut line).await?;
    if read == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "the connection ended before a request arrived",
        ));
    }
    serde_json::from_str(line.trim())
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

/// Write one JSON-RPC line and flush it, so the peer sees it without waiting.
async fn write_json(writer: &mut WriteHalf<NamedPipeServer>, value: &Value) -> std::io::Result<()> {
    let mut encoded = value.to_string();
    encoded.push('\n');
    writer.write_all(encoded.as_bytes()).await?;
    writer.flush().await
}

/// Poll for the child's exit until `budget` runs out, killing it on the way out so
/// a failure cannot leave a process behind.
fn wait_for_exit(child: &mut Child, budget: Duration) -> Option<ExitStatus> {
    child.wait_until(Instant::now() + budget).ok()
}

/// Read whatever both captured streams hold, so a failure can show them.
fn capture(child: &mut Child) -> (Vec<u8>, String) {
    let (out, err) = child.partial_capture().expect("bounded partial capture");
    (out, String::from_utf8_lossy(&err).into_owned())
}
