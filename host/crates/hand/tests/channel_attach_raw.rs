//! `channel attach` on a raw terminal, driven through the real `hand` binary
//! with stdin on a pty from `nix::pty::openpty`.
//!
//! Each test snapshots the terminal's `termios` before the process starts and
//! compares it with the mode left behind, so raw mode and its restoration are
//! observed on the terminal itself rather than inferred from output. The stand-in
//! endpoint owns no channel state: it answers the lazy-start probe, acknowledges
//! the attachment, then reads the client's `channel.input` notifications and
//! writes whatever a test scripts.
//!
//! The pty also makes the ordering observable: a test opens its gate only after
//! it has seen raw mode, and the stand-in writes its first bytes only once the
//! gate opens. An attach that emitted before going raw would never be released.

// Stdin is a pty from `nix::pty` and the stand-in daemon is a Unix socket.
#![cfg(unix)]

mod common;

use std::fs::File;
use std::io::{BufReader, Write};
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::ExitStatusExt;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::attach::{
    parse_jsonl, read_input, read_input_exactly, read_value, wait_for_exit, write_ack, write_data,
    write_error, write_json, write_lease, Log,
};
use common::{stderr_json, Child, Sandbox};
use hand_contracts::{ChannelData, JSONRPC_VERSION, METHOD_CHANNEL_ATTACH, METHOD_DAEMON_STATUS};
use nix::pty::{openpty, OpenptyResult};
use nix::sys::signal::Signal;
use nix::sys::termios::{self, LocalFlags, Termios};
use serde_json::{json, Value};

/// A pty pair: the child's stdin is the slave, the test types on the master and
/// reads the terminal mode from the slave device the child holds.
struct Pty {
    master: common::process::Writer,
    slave: OwnedFd,
}

impl Pty {
    fn open(sandbox: &Sandbox) -> Self {
        let OpenptyResult { master, slave } = openpty(None, None).expect("a pty pair");
        let master: File = master.into();
        Self {
            master: common::process::Writer::from_pipe(
                master,
                Instant::now() + common::process::EXECUTION,
            )
            .owned_by(&sandbox.registry()),
            slave,
        }
    }

    /// The terminal mode the child's stdin device is in right now.
    fn mode(&self) -> Termios {
        termios::tcgetattr(&self.slave).expect("the pty termios")
    }

    /// Type `bytes` on the terminal.
    fn type_bytes(&mut self, bytes: &[u8]) {
        self.master.write_all(bytes).expect("a terminal write");
        self.master.flush().expect("a terminal flush");
    }

    /// The slave device, for the child's stdin.
    fn child_stdin(&self) -> Stdio {
        Stdio::from(self.slave.try_clone().expect("a slave clone"))
    }
}

/// Whether `mode` is the mode the attachment promises: canonical buffering,
/// echo, and signal or extension processing are off.
///
/// Those are exactly the flags a fresh pty starts with and raw mode clears, so
/// this check discriminates raw mode from the mode found at entry. It does not
/// cover `VMIN`/`VTIME`: a fresh pty already has one byte per read and no
/// inter-byte timer, so checking them would prove nothing.
fn is_raw(mode: &Termios) -> bool {
    !mode
        .local_flags
        .intersects(LocalFlags::ICANON | LocalFlags::ECHO | LocalFlags::ISIG | LocalFlags::IEXTEN)
}

/// The terminal is back in the mode it was found in.
///
/// The comparison is field by field because one bit cannot be compared whole:
/// the terminal driver raises `PENDIN` while input is still unread, so a terminal
/// that had bytes typed into it reports the bit and one that did not does not.
/// The attachment restores the mode it found; the driver deciding there is input
/// to retype is not a mode anything set, so it is excluded here.
fn assert_restored(pty: &Pty, before: &Termios, what: &str) {
    let after = pty.mode();
    assert_eq!(after.input_flags, before.input_flags, "{what}: input flags");
    assert_eq!(
        after.output_flags, before.output_flags,
        "{what}: output flags"
    );
    assert_eq!(
        after.control_flags, before.control_flags,
        "{what}: control flags"
    );
    assert_eq!(
        after.control_chars, before.control_chars,
        "{what}: control characters"
    );
    assert_eq!(
        after.local_flags.difference(LocalFlags::PENDIN),
        before.local_flags.difference(LocalFlags::PENDIN),
        "{what}: local flags"
    );
    assert_eq!(
        termios::cfgetispeed(&after),
        termios::cfgetispeed(before),
        "{what}: input speed"
    );
    assert_eq!(
        termios::cfgetospeed(&after),
        termios::cfgetospeed(before),
        "{what}: output speed"
    );
    #[cfg(any(target_os = "linux", target_os = "android"))]
    assert_eq!(
        after.line_discipline, before.line_discipline,
        "{what}: line discipline"
    );
}

/// Poll the terminal until it is raw, or fail with what the test was waiting for.
fn wait_until_raw(pty: &Pty, before: &Termios, what: &str) -> Termios {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let now = pty.mode();
        if is_raw(&now) {
            assert!(
                now != *before,
                "raw mode must differ from the mode found at entry"
            );
            return now;
        }
        assert!(
            Instant::now() < deadline,
            "the terminal never became raw while waiting for {what}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

/// A one-shot gate the stand-in waits on until the test has observed raw mode.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    wake: Condvar,
}

impl Gate {
    /// Let the stand-in proceed.
    fn open(&self) {
        *self.open.lock().expect("an unpoisoned gate") = true;
        self.wake.notify_all();
    }

    /// Wait, briefly, for the test to open the gate.
    fn wait(&self) {
        let open = self.open.lock().expect("an unpoisoned gate");
        let (open, timeout) = self
            .wake
            .wait_timeout_while(open, Duration::from_secs(10), |open| !*open)
            .expect("a gate wait");
        assert!(!timeout.timed_out(), "the test never opened the gate");
        drop(open);
    }
}

/// One scripted attachment: the connection index, the request id, the two
/// halves of the dedicated connection and the shared log.
type Handler = dyn Fn(usize, Value, UnixStream, BufReader<UnixStream>, &Log) + Send + Sync;

/// One row of a check table: the case name and its own fixture and assertions.
type Check = (&'static str, fn(&'static str));

/// A stand-in endpoint that answers the lazy-start probe and runs `handler` for
/// each attachment on its own connection.
struct StandIn {
    _cleanup: common::threads::ThreadResource,
    log: Arc<Log>,
}

impl StandIn {
    fn start<F>(sandbox: &Sandbox, handler: F) -> Self
    where
        F: Fn(usize, Value, UnixStream, BufReader<UnixStream>, &Log) + Send + Sync + 'static,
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
        let attachments = Arc::new(AtomicUsize::new(0));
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
    handler: &Handler,
    log: &Arc<Log>,
    attachments: &AtomicUsize,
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
        .unwrap_or_default();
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
    if method != METHOD_CHANNEL_ATTACH {
        return;
    }
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let index = attachments.fetch_add(1, Ordering::SeqCst);
    handler(index, id, writer, reader, log);
}

/// Read input until the client half-closes the connection.
fn drain_input(reader: &mut BufReader<UnixStream>, log: &Log, connection: usize) {
    while read_input(reader, log, connection).is_some() {}
}

/// Wait until the stand-in has received at least `expected` input bytes.
fn wait_for_input(log: &Log, connection: usize, expected: usize, what: &str) -> Vec<u8> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let bytes = log.input_bytes(connection);
        if bytes.len() >= expected {
            return bytes;
        }
        assert!(
            Instant::now() < deadline,
            "the stand-in received {} of {expected} bytes while waiting for {what}",
            bytes.len()
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn spawn_attach(sandbox: &Sandbox, args: &[&str], stdin: Stdio) -> Child {
    sandbox
        .std_command()
        .args(["channel", "attach"])
        .args(args)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("attach spawns")
}

/// Raw mode frames the attachment: it starts before the first replayed byte, the
/// escape prefix resolves one byte at a time, control bytes are data, and every
/// end restores the terminal.
///
/// Every case owns its own sandbox and its own checked shutdown, so merging them
/// does not merge their fixtures.
#[test]
fn raw_mode_frames_and_ends_the_attachment() {
    let cases: [Check; 7] = [
        (
            "raw mode starts before replay",
            raw_mode_starts_before_replay,
        ),
        ("the escape prefix", escape_prefix_passes_one_byte_through),
        (
            "control bytes as data",
            control_bytes_are_data_and_do_not_end_the_attachment,
        ),
        (
            "the exit sequence",
            exit_sequence_exits_zero_and_restores_the_terminal,
        ),
        ("a daemon error", daemon_error_restores_the_terminal),
        (
            "a pause holding raw mode",
            a_paused_attachment_holds_raw_mode_and_sends_nothing,
        ),
        (
            "typing after recovery",
            recovery_restores_typing_over_a_raw_terminal,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// Piped stdin is a non-terminal: its bytes are data, end of file ends the
/// attachment, and no handler swallows a signal.
///
/// Every case owns its own sandbox and its own checked shutdown, so merging them
/// does not merge their fixtures.
#[test]
fn a_piped_attachment_is_data_until_a_signal_ends_it() {
    let cases: [Check; 2] = [
        (
            "byte-exact input and end of file",
            piped_stdin_is_byte_exact_and_eof_ends_the_attachment,
        ),
        (
            "SIGTERM with no handler",
            sigterm_kills_a_piped_attachment_by_signal,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// Raw mode is in effect after the acknowledgement and before the first replayed
/// byte: the stand-in writes that byte only once the test has seen the terminal
/// raw, so an attach that streamed first would never be released.
fn raw_mode_starts_before_replay(case: &'static str) {
    let sandbox = Sandbox::new("attach-raw-before-replay");
    let gate = Arc::new(Gate::default());
    let handler_gate = Arc::clone(&gate);
    let _stand_in = StandIn::start(&sandbox, move |_index, id, mut writer, _reader, _log| {
        write_ack(&mut writer, &id, "front-lock", "serial:0");
        handler_gate.wait();
        write_data(&mut writer, "front-lock", "serial:0", b"replay");
        let _ = writer.shutdown(Shutdown::Write);
    });

    let pty = Pty::open(&sandbox);
    let before = pty.mode();
    assert!(
        !is_raw(&before),
        "{case}: a fresh pty starts in canonical mode"
    );
    let child = spawn_attach(&sandbox, &["serial:0", "--tail", "2M"], pty.child_stdin());

    let raw = wait_until_raw(
        &pty,
        &before,
        &format!("{case}: the attach acknowledgement"),
    );
    assert!(
        is_raw(&raw),
        "{case}: the terminal is raw before any output"
    );
    gate.open();

    let output = child.wait_with_output().expect("attach output");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: attach failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout, b"replay",
        "{case}: replay is the only output and it followed raw mode"
    );
    assert_restored(
        &pty,
        &before,
        "{case}: the terminal is back in the mode found at entry",
    );
    assert!(
        !is_raw(&pty.mode()),
        "{case}: raw mode does not survive the attachment"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// `Ctrl-A Ctrl-A` sends one literal `0x01` and `Ctrl-A` followed by another
/// byte sends only that byte; nothing else reaches the daemon.
fn escape_prefix_passes_one_byte_through(case: &'static str) {
    let sandbox = Sandbox::new("attach-raw-escape-prefix");
    let stand_in = StandIn::start(&sandbox, move |index, id, mut writer, mut reader, log| {
        write_ack(&mut writer, &id, "front-lock", "serial:1");
        let input = read_input_exactly(&mut reader, log, index, 2);
        assert_eq!(
            input, b"\x01x",
            "{case}: Ctrl-A Ctrl-A is one literal 0x01 and Ctrl-A x is x"
        );
        let _ = writer.shutdown(Shutdown::Write);
    });

    let mut pty = Pty::open(&sandbox);
    let before = pty.mode();
    let child = spawn_attach(&sandbox, &["serial:1"], pty.child_stdin());
    wait_until_raw(&pty, &before, "the escape prefix");
    // Four typed bytes resolve to two sent bytes: the prefix is consumed both
    // times and never forwarded.
    pty.type_bytes(b"\x01\x01\x01x");

    let output = child.wait_with_output().expect("attach output");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: attach failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        stand_in.log().input_bytes(0),
        b"\x01x",
        "{case}: the daemon received exactly the resolved bytes"
    );
    assert_restored(&pty, &before, "{case}: the terminal is restored");
    sandbox.shutdown().expect("checked test cleanup");
}

/// `Ctrl-C`, `Ctrl-D`, `Ctrl-Z` and `Ctrl-\` are ordinary data in raw mode: they
/// arrive as their bytes, raise no signal, produce no end-of-file, and leave the
/// attachment open until the exit sequence.
fn control_bytes_are_data_and_do_not_end_the_attachment(case: &'static str) {
    let sandbox = Sandbox::new("attach-raw-control-bytes");
    let _stand_in = StandIn::start(&sandbox, move |index, id, mut writer, mut reader, log| {
        write_ack(&mut writer, &id, "front-lock", "serial:2");
        let input = read_input_exactly(&mut reader, log, index, 4);
        assert_eq!(
            input, b"\x03\x04\x1a\x1c",
            "{case}: Ctrl-C, Ctrl-D, Ctrl-Z and Ctrl-\\ are plain bytes"
        );
        drain_input(&mut reader, log, index);
        let _ = writer.shutdown(Shutdown::Write);
    });

    let mut pty = Pty::open(&sandbox);
    let before = pty.mode();
    let mut child = spawn_attach(&sandbox, &["serial:2"], pty.child_stdin());
    wait_until_raw(&pty, &before, &format!("{case}: the control bytes"));
    pty.type_bytes(b"\x03\x04\x1a\x1c");

    let log = _stand_in.log();
    let received = wait_for_input(log, 0, 4, &format!("{case}: four control bytes"));
    assert_eq!(
        received, b"\x03\x04\x1a\x1c",
        "{case}: the bytes arrive and none of them ends the attachment"
    );
    assert!(
        child.try_wait().expect("try_wait").is_none(),
        "{case}: no control byte ends the attachment"
    );

    pty.type_bytes(b"\x01\x03");
    let status = wait_for_exit(&mut child, Duration::from_secs(10))
        .unwrap_or_else(|error| panic!("{case}: the exit sequence ends the attachment: {error}"));
    assert_eq!(
        status.code(),
        Some(0),
        "{case}: the exit sequence still closes the attachment"
    );
    assert_restored(&pty, &before, "{case}: the terminal is restored");
    sandbox.shutdown().expect("checked test cleanup");
}

/// The terminal stays raw through a lease pause: the exit sequence typed while the
/// channel is lent ends the attachment without ever reaching the port, and typing
/// after recovery is delivered like any other input.
fn a_paused_attachment_holds_raw_mode_and_sends_nothing(case: &'static str) {
    let sandbox = Sandbox::new("attach-raw-lease-escape");
    let gate = Arc::new(Gate::default());
    let handler_gate = Arc::clone(&gate);
    let stand_in = StandIn::start(&sandbox, move |index, id, mut writer, mut reader, log| {
        write_ack(&mut writer, &id, "front-lock", "serial:0");
        write_lease(
            &mut writer,
            "front-lock",
            "serial:0",
            "lent",
            Some("download"),
        );
        handler_gate.wait();
        drain_input(&mut reader, log, index);
        let _ = writer.shutdown(Shutdown::Write);
    });

    let mut pty = Pty::open(&sandbox);
    let before = pty.mode();
    let child = spawn_attach(&sandbox, &["serial:0"], pty.child_stdin());
    let paused = wait_until_raw(&pty, &before, case);
    gate.open();
    thread::sleep(Duration::from_millis(100));
    assert_restored(&pty, &paused, "{case}: the pause does not change the mode");
    pty.type_bytes(b"\x01\x03");

    let output = child.wait_with_output().expect("attach output");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: the escape ends a paused attachment: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a pause carries no captured bytes"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr)
            .lines()
            .map(|line| line.split_once(' ').expect("a timestamp").1)
            .collect::<Vec<_>>(),
        vec!["serial:0 lent to download; waiting for the lease to end (Ctrl-A Ctrl-C detaches)"],
        "{case}: the pause is explained once"
    );
    assert_eq!(
        stand_in.log().input_bytes(0),
        b"",
        "{case}: neither the escape nor anything else reached the port"
    );
    assert_restored(
        &pty,
        &before,
        "{case}: the terminal is back in the mode found at entry",
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// Raw input typed after recovery reaches the port: the pause delays bytes, it
/// does not disable the terminal.
fn recovery_restores_typing_over_a_raw_terminal(case: &'static str) {
    let sandbox = Sandbox::new("attach-raw-lease-typing");
    let stand_in = StandIn::start(&sandbox, move |index, id, mut writer, mut reader, log| {
        write_ack(&mut writer, &id, "front-lock", "serial:1");
        write_lease(
            &mut writer,
            "front-lock",
            "serial:1",
            "lent",
            Some("download"),
        );
        thread::sleep(Duration::from_millis(100));
        write_lease(&mut writer, "front-lock", "serial:1", "released", None);
        write_lease(&mut writer, "front-lock", "serial:1", "resumed", None);
        assert_eq!(
            read_input_exactly(&mut reader, log, index, 2),
            b"ok",
            "{case}: fresh input after recovery is data again"
        );
        let _ = writer.shutdown(Shutdown::Write);
    });

    let mut pty = Pty::open(&sandbox);
    let before = pty.mode();
    let child = spawn_attach(&sandbox, &["serial:1"], pty.child_stdin());
    let raw = wait_until_raw(&pty, &before, case);
    assert!(is_raw(&raw), "{case}: typing happens over raw mode");

    thread::sleep(Duration::from_millis(250));
    pty.type_bytes(b"ok");
    let output = child.wait_with_output().expect("attach output");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: the attachment closes cleanly: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        stand_in.log().input_bytes(0),
        b"ok",
        "{case}: exactly the bytes typed after recovery reached the port"
    );
    assert_restored(&pty, &before, "{case}: the terminal is restored");
    sandbox.shutdown().expect("checked test cleanup");
}

/// `Ctrl-A Ctrl-C` ends the attachment with status 0 and restores the terminal.
fn exit_sequence_exits_zero_and_restores_the_terminal(case: &'static str) {
    let sandbox = Sandbox::new("attach-raw-exit-sequence");
    let stand_in = StandIn::start(&sandbox, move |index, id, mut writer, mut reader, log| {
        write_ack(&mut writer, &id, "front-lock", "serial:3");
        drain_input(&mut reader, log, index);
        let _ = writer.shutdown(Shutdown::Write);
    });

    let mut pty = Pty::open(&sandbox);
    let before = pty.mode();
    let child = spawn_attach(&sandbox, &["serial:3"], pty.child_stdin());
    wait_until_raw(&pty, &before, "the exit sequence");
    pty.type_bytes(b"\x01\x03");

    let output = child.wait_with_output().expect("attach output");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: the exit sequence is a clean exit: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "{case}: a clean exit carries no diagnostic"
    );
    assert_eq!(
        stand_in.log().input_bytes(0),
        b"",
        "{case}: the exit sequence itself is never sent as a byte"
    );
    assert_restored(
        &pty,
        &before,
        "{case}: the terminal is back in the mode found at entry",
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A structured daemon failure exits nonzero and still restores the terminal.
///
/// The failure is scripted only after the test has seen raw mode, so the restore
/// assertion cannot hold on an attachment that never entered it.
fn daemon_error_restores_the_terminal(case: &'static str) {
    let sandbox = Sandbox::new("attach-raw-daemon-error");
    let gate = Arc::new(Gate::default());
    let handler_gate = Arc::clone(&gate);
    let _stand_in = StandIn::start(&sandbox, move |_index, id, mut writer, _reader, _log| {
        write_ack(&mut writer, &id, "front-lock", "serial:0");
        handler_gate.wait();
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

    let pty = Pty::open(&sandbox);
    let before = pty.mode();
    let child = spawn_attach(&sandbox, &["serial:0"], pty.child_stdin());
    let raw = wait_until_raw(&pty, &before, &format!("{case}: the scripted daemon error"));
    assert!(
        is_raw(&raw),
        "{case}: the failure is answered while the terminal is raw"
    );
    gate.open();

    let output = child.wait_with_output().expect("attach output");
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a daemon failure exits 1"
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
    assert_restored(
        &pty,
        &before,
        "{case}: a failed attachment restores the terminal",
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// Deliver `signal` during a raw attachment and check the exit status and the
/// restored terminal.
fn assert_signal_restores(name: &str, signal: Signal, expected: i32) {
    let sandbox = Sandbox::new(name);
    let stand_in = StandIn::start(&sandbox, |index, id, mut writer, mut reader, log| {
        write_ack(&mut writer, &id, "front-lock", "serial:0");
        drain_input(&mut reader, log, index);
        let _ = writer.shutdown(Shutdown::Write);
    });

    let pty = Pty::open(&sandbox);
    let before = pty.mode();
    let mut child = spawn_attach(&sandbox, &["serial:0"], pty.child_stdin());
    wait_until_raw(&pty, &before, &format!("{name}: the signal"));

    child.signal(signal).expect("the signal is delivered");
    let status = wait_for_exit(&mut child, Duration::from_secs(10))
        .unwrap_or_else(|error| panic!("{name}: a caught {signal:?} ends the attachment: {error}"));
    assert_eq!(
        status.code(),
        Some(expected),
        "{name}: a caught {signal:?} exits with 128 + the signal number"
    );
    assert_restored(
        &pty,
        &before,
        &format!("{name}: {signal:?} restores the terminal before exiting"),
    );
    assert_eq!(
        stand_in.log().input_bytes(0),
        b"",
        "{name}: the signal is not forwarded as input"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// `SIGINT` restores the terminal and ends the process with 130.
#[test]
fn sigint_during_a_raw_attachment_exits_130_and_restores_the_terminal() {
    assert_signal_restores("attach-raw-sigint", Signal::SIGINT, 130);
}

/// `SIGTERM` restores the terminal and ends the process with 143.
#[test]
fn sigterm_during_a_raw_attachment_exits_143_and_restores_the_terminal() {
    assert_signal_restores("attach-raw-sigterm", Signal::SIGTERM, 143);
}

/// `SIGHUP` restores the terminal and ends the process with 129.
#[test]
fn sighup_during_a_raw_attachment_exits_129_and_restores_the_terminal() {
    assert_signal_restores("attach-raw-sighup", Signal::SIGHUP, 129);
}

/// `SIGQUIT` restores the terminal and ends the process with 131.
#[test]
fn sigquit_during_a_raw_attachment_exits_131_and_restores_the_terminal() {
    assert_signal_restores("attach-raw-sigquit", Signal::SIGQUIT, 131);
}

/// Piped stdin is a non-terminal, so no signal handler is installed and
/// `SIGTERM` must kill the process by signal rather than produce an exit status.
///
/// The attachment is proven live first: a byte typed on the pipe reaches the
/// stand-in and the process is still running. stdin stays open until after the
/// signal, so neither end of file nor a closed socket can be what ended it, and
/// both waits are bounded instead of hanging.
fn sigterm_kills_a_piped_attachment_by_signal(case: &'static str) {
    let sandbox = Sandbox::new("attach-raw-piped-sigterm");
    let stand_in = StandIn::start(&sandbox, move |index, id, mut writer, mut reader, log| {
        write_ack(&mut writer, &id, "front-lock", "serial:0");
        drain_input(&mut reader, log, index);
        let _ = writer.shutdown(Shutdown::Write);
    });

    let mut child = spawn_attach(&sandbox, &["serial:0"], Stdio::piped());
    let mut stdin = child.stdin.take().expect("the child stdin");
    stdin
        .write_all(b"live")
        .and_then(|()| stdin.flush())
        .expect("write stdin");

    let received = wait_for_input(
        stand_in.log(),
        0,
        4,
        &format!("{case}: the attachment to be live"),
    );
    assert_eq!(received, b"live", "{case}: the attachment forwarded stdin");
    assert!(
        child.try_wait().expect("try_wait").is_none(),
        "{case}: the attachment is still running when the signal is delivered"
    );

    child
        .signal(Signal::SIGTERM)
        .expect("the signal is delivered");
    let status = wait_for_exit(&mut child, Duration::from_secs(10)).unwrap_or_else(|error| {
        panic!("{case}: the process ends after SIGTERM instead of hanging: {error}")
    });
    assert_eq!(
        status.signal(),
        Some(Signal::SIGTERM as i32),
        "{case}: a non-terminal attachment keeps the default disposition and dies by signal"
    );
    assert_eq!(
        status.code(),
        None,
        "{case}: death by signal leaves no exit status, so no handler ran"
    );

    // Only now may stdin close; it was still open when the signal was sent.
    drop(stdin);
    sandbox.shutdown().expect("checked test cleanup");
}

/// Piped stdin is untouched: `0x01` and control bytes are data, the daemon
/// receives every byte unchanged, and end of file still ends the attachment.
fn piped_stdin_is_byte_exact_and_eof_ends_the_attachment(case: &'static str) {
    let sandbox = Sandbox::new("attach-raw-piped-stdin");
    let stand_in = StandIn::start(&sandbox, move |index, id, mut writer, mut reader, log| {
        write_ack(&mut writer, &id, "front-lock", "serial:2");
        read_input_exactly(&mut reader, log, index, 7);
        let _ = writer.shutdown(Shutdown::Write);
    });

    let mut child = spawn_attach(&sandbox, &["serial:2"], Stdio::piped());
    let mut stdin = child.stdin.take().expect("the child stdin");
    stdin
        .write_all(b"\x01\x03\x00\xffA\x01\x1c")
        .and_then(|()| stdin.flush())
        .expect("write stdin");
    drop(stdin);

    let output = child.wait_with_output().expect("attach output");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: end of file still ends the attachment: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        stand_in.log().input_bytes(0),
        b"\x01\x03\x00\xffA\x01\x1c",
        "{case}: a pipe bypasses the escape machine and reaches the daemon unchanged"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// Raw mode coexists with `--tail`, `--record` and `--json`: replay precedes live
/// bytes, the record holds received bytes only, each payload is one JSONL object,
/// and escape handling applies to stdin only.
#[test]
fn raw_attach_with_tail_record_and_json_keeps_their_meaning() {
    let sandbox = Sandbox::new("attach-raw-tail-record-json");
    let record = sandbox.root().join("raw.json.bin");
    let stand_in = StandIn::start(&sandbox, |index, id, mut writer, mut reader, log| {
        write_ack(&mut writer, &id, "front-lock", "serial:3");
        write_data(&mut writer, "front-lock", "serial:3", b"replay");
        write_data(&mut writer, "front-lock", "serial:3", b"live");
        // Bytes received from the daemon are never unescaped.
        write_data(&mut writer, "front-lock", "serial:3", b"\x01\x03");
        let input = read_input_exactly(&mut reader, log, index, 1);
        assert_eq!(
            input, b"\x01",
            "the prefix resolves on stdin while received bytes stay as they are"
        );
        let _ = writer.shutdown(Shutdown::Write);
    });

    let mut pty = Pty::open(&sandbox);
    let before = pty.mode();
    let record_text = record.to_str().expect("utf-8 path");
    let child = spawn_attach(
        &sandbox,
        &[
            "serial:3",
            "--tail",
            "2M",
            "--record",
            record_text,
            "--json",
        ],
        pty.child_stdin(),
    );
    wait_until_raw(&pty, &before, "the recorded attachment");
    pty.type_bytes(b"\x01\x01");

    let output = child.wait_with_output().expect("attach output");
    assert_eq!(
        output.status.code(),
        Some(0),
        "attach failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        parse_jsonl(&output.stdout),
        vec![
            json!({"dut": "front-lock", "channel": "serial:3", "data": ChannelData::from_bytes(b"replay").as_str()}),
            json!({"dut": "front-lock", "channel": "serial:3", "data": ChannelData::from_bytes(b"live").as_str()}),
            json!({"dut": "front-lock", "channel": "serial:3", "data": ChannelData::from_bytes(b"\x01\x03").as_str()}),
        ],
        "one JSONL object per payload, replay before live, received bytes unescaped"
    );
    assert_eq!(
        std::fs::read(&record).expect("the record file"),
        b"replaylive\x01\x03",
        "the record holds received bytes only and never stdin"
    );
    assert_eq!(
        stand_in.log().input_bytes(0),
        b"\x01",
        "stdin is escaped while the record keeps received bytes"
    );
    assert_restored(&pty, &before, "the terminal is restored");
    sandbox.shutdown().expect("checked test cleanup");
}
